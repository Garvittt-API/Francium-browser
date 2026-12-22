param([string]$Folder, [int]$Skip)
# Temporary: returns small JPEG screenshots as annotations.
Add-Type -AssemblyName System.Drawing
foreach ($file in (Get-ChildItem $Folder -Filter *.png | Sort-Object Name | Select-Object -Skip $Skip -First 8)) {
    $image = [System.Drawing.Image]::FromFile($file.FullName)
    $width = 720
    $small = New-Object System.Drawing.Bitmap $image, $width, ([int]($image.Height * $width / $image.Width))
    $codec = [System.Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object MimeType -eq 'image/jpeg'
    foreach ($quality in 75, 60, 45, 30) {
        $options = New-Object System.Drawing.Imaging.EncoderParameters 1
        $options.Param[0] = New-Object System.Drawing.Imaging.EncoderParameter ([System.Drawing.Imaging.Encoder]::Quality), ([long]$quality)
        $stream = New-Object IO.MemoryStream
        $small.Save($stream, $codec, $options)
        $data = [Convert]::ToBase64String($stream.ToArray())
        if ($data.Length -lt 60000) { break }
    }
    Write-Host "::notice title=shot-$($file.BaseName)::$data"
    $image.Dispose(); $small.Dispose()
}
