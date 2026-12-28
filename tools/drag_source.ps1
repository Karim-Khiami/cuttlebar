# A small window that begins to drag a file as soon as the button goes down on it.
# live_extras.py uses it. It prints its place, and what became of the file.
param([string]$File)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Name Dpi -Namespace Test -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);'
[void][Test.Dpi]::SetProcessDpiAwarenessContext([IntPtr](-4))
$form = New-Object System.Windows.Forms.Form -Property @{
    Text = 'Drag source'; TopMost = $true; ShowInTaskbar = $false; StartPosition = 'Manual'
    Location = New-Object System.Drawing.Point 200, 200; Size = New-Object System.Drawing.Size 260, 160
}
$form.Add_MouseDown({
    $list = New-Object System.Collections.Specialized.StringCollection
    [void]$list.Add($File)
    $data = New-Object System.Windows.Forms.DataObject
    $data.SetFileDropList($list)
    [Console]::Out.WriteLine($form.DoDragDrop($data, 'Copy, Link'))
    $form.Close()
})
$form.Add_Shown({
    $at = $form.PointToScreen((New-Object System.Drawing.Point 100, 60))
    [Console]::Out.WriteLine((@{ x = $at.X; y = $at.Y; window = $form.Handle.ToInt64() } | ConvertTo-Json -Compress))
})
[System.Windows.Forms.Application]::Run($form)
