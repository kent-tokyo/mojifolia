# A window with standard controls for tests/windows.rs.
# The test writes "move" or "change" to the file $flag to have the window do so.
param($flag)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$script:word = "承認"
$form = New-Object System.Windows.Forms.Form
$form.Text = "mojifolia desktop test"
$form.ClientSize = New-Object System.Drawing.Size(420, 240)
$y = 20
foreach ($text in "保存", "保存先", "キャンセル") {
    $button = New-Object System.Windows.Forms.Button
    $button.Text = $text
    $button.SetBounds(20, $y, 140, 32)
    $form.Controls.Add($button)
    $y += 44
}
$password = New-Object System.Windows.Forms.TextBox
$password.UseSystemPasswordChar = $true
$password.Text = "himitsu"
$password.SetBounds(20, 160, 140, 24)
$form.Controls.Add($password)
# Text that only a picture of the window can show to a program.
$form.Add_Paint({
    param($sender, $e)
    $font = New-Object System.Drawing.Font("Yu Gothic UI", 20)
    $e.Graphics.DrawString($script:word, $font, [System.Drawing.Brushes]::Black, 240, 40)
})
$timer = New-Object System.Windows.Forms.Timer
$timer.Interval = 100
$timer.Add_Tick({
    if (Test-Path -LiteralPath $flag) {
        $what = Get-Content -LiteralPath $flag -Raw
        Remove-Item -LiteralPath $flag
        if ($what -eq "move") { $form.Left += 60 }
        if ($what -eq "change") {
            $script:word = "却下"
            $form.ClientSize = New-Object System.Drawing.Size(480, 280)
            $form.Invalidate()
        }
    }
})
$timer.Start()
[System.Windows.Forms.Application]::Run($form)
