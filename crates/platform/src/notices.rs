//! The notifications that Windows keeps. They are only read, shown and
//! dismissed. Nothing is saved or written to the log.

use std::cell::RefCell;
use std::collections::HashMap;

use bar_core::day::News;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus as Access,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

use crate::{log, look};

pub struct Notices {
    listener: UserNotificationListener,
    /// Asking for the parts of one is slow, and they never change. So each one
    /// is only read once, together with the moment when it came.
    known: RefCell<HashMap<u32, (i64, News)>>,
}

/// Older ones are rarely of use.
const MOST: usize = 50;

impl Notices {
    /// `tell` is called when one comes or goes. `None` without the permission.
    pub fn open(tell: impl Fn() + Send + Sync + 'static) -> Option<Self> {
        let listener = UserNotificationListener::Current().ok()?;
        let access = listener.GetAccessStatus();
        if access != Ok(Access::Allowed) {
            log::write(&format!("notifications: access is {access:?}"));
            return None;
        }
        let listening = listener.NotificationChanged(&TypedEventHandler::new(move |_, _| {
            tell();
            Ok(())
        }));
        if let Err(e) = listening {
            log::write(&format!("no news about notifications, so they are read each minute: {e}"));
        }
        Some(Self { listener, known: RefCell::default() })
    }

    /// The newest ones first.
    pub fn read(&self) -> Option<Vec<News>> {
        let list = self.listener.GetNotificationsAsync(NotificationKinds::Toast);
        let list = match list.and_then(|l| l.join()) {
            Ok(list) => list,
            Err(e) => {
                log::write(&format!("reading the notifications: {e}"));
                return None;
            }
        };
        let mut known = self.known.borrow_mut();
        let mut there = HashMap::new();
        for notice in list {
            let Ok(id) = notice.Id() else { continue };
            // A number can be used again, but not at the same moment.
            let created = notice.CreationTime().map(|t| t.universal_time);
            let old = known.remove(&id).filter(|(time, _)| Ok(*time) == created);
            if let Some(news) = old.or_else(|| describe(id, &notice).ok()) {
                there.insert(id, news);
            }
        }
        let mut news: Vec<_> = there.values().cloned().collect();
        *known = there;
        news.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
        news.truncate(MOST);
        // Yesterday's time becomes a date, so this part is always new.
        let with_time =
            |(time, news)| News { time: look::moment(time).unwrap_or_default(), ..news };
        Some(news.into_iter().map(with_time).collect())
    }

    pub fn dismiss(&self, ids: &[u32]) {
        for id in ids {
            // An error means that it is gone already.
            let _ = self.listener.RemoveNotification(*id);
        }
    }
}

fn describe(id: u32, notice: &UserNotification) -> windows::core::Result<(i64, News)> {
    let visual = notice.Notification()?.Visual()?;
    let binding = visual.GetBinding(&KnownNotificationBindings::ToastGeneric()?)?;
    let mut lines = binding
        .GetTextElements()?
        .into_iter()
        .filter_map(|line| line.Text().ok())
        .map(|line| line.to_string_lossy().split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty());
    let title = lines.next().unwrap_or_default();
    let text = lines.collect::<Vec<_>>().join(" ");
    let app = notice.AppInfo().ok();
    let name = app.as_ref().and_then(|a| a.DisplayInfo().ok()?.DisplayName().ok());
    let app_id = app.and_then(|a| a.AppUserModelId().ok()).map(|id| id.to_string_lossy());
    let time = notice.CreationTime()?.universal_time;
    let news = News {
        id,
        app: name.map(|n| n.to_string_lossy()).unwrap_or_default(),
        open: app_id.filter(|id| !id.is_empty()).map(|id| format!("shell:AppsFolder\\{id}")),
        title,
        text,
        time: String::new(),
    };
    Ok((time, news))
}
