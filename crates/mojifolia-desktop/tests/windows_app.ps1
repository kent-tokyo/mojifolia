# A window with standard controls for tests/windows.rs.
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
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
    $e.Graphics.DrawString("承認", $font, [System.Drawing.Brushes]::Black, 240, 40)
})
[System.Windows.Forms.Application]::Run($form)
