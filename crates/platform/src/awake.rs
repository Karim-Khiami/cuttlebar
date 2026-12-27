//! Keeps the screen on, for example during a long download or a talk.

use windows::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, EXECUTION_STATE,
    SetThreadExecutionState,
};

use crate::Result;

/// Windows remembers this for the calling thread, and forgets it when the thread
/// ends. So call it from the main thread: when the bar closes or crashes, the
/// screen can turn off again.
pub fn keep(on: bool) -> Result<()> {
    let wish = match on {
        true => ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
        false => ES_CONTINUOUS,
    };
    // SAFETY: plain numbers.
    match unsafe { SetThreadExecutionState(wish) } {
        EXECUTION_STATE(0) => Err("Windows didn't let the screen stay on".into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_remembers_the_wish_and_forgets_it_again() {
        keep(true).unwrap();
        // SAFETY: plain numbers. The answer is what was set before.
        let before = unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
        assert_eq!(before, ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
        keep(false).unwrap();
    }
}
