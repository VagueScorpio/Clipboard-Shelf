# Builds docs/ClipboardShelf-Manual.docx from docs/manual.md. Needs Pandoc.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..\docs')
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$work = Join-Path ([IO.Path]::GetTempPath()) "shelf-manual-$PID"; [void](New-Item -ItemType Directory $work)
try {
    # Pandoc's own template with this manual's fonts, colors and page numbers.
    cmd /c "pandoc --print-default-data-file reference.docx > `"$work\reference.docx`""
    $zip = [IO.Compression.ZipFile]::Open("$work\reference.docx", 'Update')
    function Edit-Part($Name, [scriptblock]$Change) {
        $entry = $zip.GetEntry($Name); $reader = [IO.StreamReader]::new($entry.Open()); $text = $reader.ReadToEnd(); $reader.Close(); $entry.Delete()
        $writer = [IO.StreamWriter]::new($zip.CreateEntry($Name).Open(), [Text.UTF8Encoding]::new($false)); $writer.Write((& $Change $text)); $writer.Close()
    }
    $font = '<w:rFonts w:ascii="Segoe UI" w:hAnsi="Segoe UI" w:cs="Segoe UI" w:eastAsia="Segoe UI"/>'
    function Style($Id, $Name, $Size, $Before, $After, $Extra = '', $More = '', $Based = '<w:basedOn w:val="Normal"/>') {
        "<w:style w:type=`"paragraph`" w:styleId=`"$Id`"><w:name w:val=`"$Name`"/>$Based<w:qFormat/><w:pPr>$More<w:spacing w:before=`"$Before`" w:after=`"$After`"/>LEVEL</w:pPr><w:rPr>$font$Extra<w:sz w:val=`"$Size`"/><w:szCs w:val=`"$Size`"/></w:rPr></w:style>"
    }
    $dark = '<w:b/><w:color w:val="1F5C57"/>'; $next = '<w:keepNext/><w:keepLines/>'
    $styles = @{
        Title = (Style 'Title' 'Title' 52 0 40 $dark $next) -replace 'LEVEL', ''
        Subtitle = (Style 'Subtitle' 'Subtitle' 26 0 240 '<w:color w:val="595959"/>' $next) -replace 'LEVEL', ''
        Heading1 = (Style 'Heading1' 'heading 1' 34 400 120 $dark $next) -replace 'LEVEL', '<w:outlineLvl w:val="0"/>'
        Heading2 = (Style 'Heading2' 'heading 2' 26 280 80 $dark $next) -replace 'LEVEL', '<w:outlineLvl w:val="1"/>'
        BlockText = (Style 'BlockText' 'Block Text' 22 120 160 '' '<w:pBdr><w:left w:val="single" w:sz="24" w:space="10" w:color="2E8B83"/></w:pBdr><w:shd w:val="clear" w:color="auto" w:fill="EDF7F6"/>') -replace 'LEVEL', '<w:ind w:left="360" w:right="360"/>'
        Compact = (Style 'Compact' 'Compact' 21 40 40) -replace 'LEVEL', ''
        ImageCaption = (Style 'ImageCaption' 'Image Caption' 19 40 200 '<w:color w:val="595959"/>') -replace 'LEVEL', ''
        CaptionedFigure = (Style 'CaptionedFigure' 'Captioned Figure' 22 120 0 '' '<w:keepNext/>') -replace 'LEVEL', ''
        Table = '<w:style w:type="table" w:default="1" w:styleId="Table"><w:name w:val="Table"/><w:semiHidden/><w:unhideWhenUsed/><w:qFormat/><w:pPr/><w:tblPr><w:tblInd w:w="0" w:type="dxa"/><w:tblBorders><w:top w:val="single" w:sz="4" w:color="BFBFBF"/><w:left w:val="single" w:sz="4" w:color="BFBFBF"/><w:bottom w:val="single" w:sz="4" w:color="BFBFBF"/><w:right w:val="single" w:sz="4" w:color="BFBFBF"/><w:insideH w:val="single" w:sz="4" w:color="BFBFBF"/><w:insideV w:val="single" w:sz="4" w:color="BFBFBF"/></w:tblBorders><w:tblCellMar><w:top w:w="40" w:type="dxa"/><w:left w:w="108" w:type="dxa"/><w:bottom w:w="40" w:type="dxa"/><w:right w:w="108" w:type="dxa"/></w:tblCellMar></w:tblPr><w:trPr><w:cantSplit/></w:trPr><w:tblStylePr w:type="firstRow"><w:rPr><w:b/></w:rPr><w:tcPr><w:shd w:val="clear" w:color="auto" w:fill="DDF0EE"/></w:tcPr></w:tblStylePr></w:style>'
    }
    Edit-Part 'word/styles.xml' {
        param($text)
        foreach ($id in $styles.Keys) {
            $pattern = "(?s)<w:style (?=[^>]*w:styleId=`"$id`")[^>]*>.*?</w:style>"
            if ($text -notmatch $pattern) { throw "The template has no style $id." }
            $text = [regex]::Replace($text, $pattern, { $styles[$id] }.GetNewClosure())
        }
        $defaults = "<w:rPrDefault><w:rPr>$font<w:sz w:val=`"22`"/><w:szCs w:val=`"22`"/><w:lang w:val=`"en-US`"/></w:rPr></w:rPrDefault>"
        [regex]::Replace($text, '(?s)<w:rPrDefault>.*?</w:rPrDefault>', $defaults)
    }
    $zip.Dispose()
    pandoc manual.md -o "$work\manual.docx" "--reference-doc=$work\reference.docx"
    if ($LASTEXITCODE) { throw 'Pandoc failed.' }
    # Page numbers, Letter paper and 1 inch margins.
    $zip = [IO.Compression.ZipFile]::Open("$work\manual.docx", 'Update')
    $w = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"'
    $writer = [IO.StreamWriter]::new($zip.CreateEntry('word/footer9.xml').Open(), [Text.UTF8Encoding]::new($false))
    $writer.Write("<?xml version=`"1.0`" encoding=`"UTF-8`" standalone=`"yes`"?><w:ftr $w><w:p><w:pPr><w:jc w:val=`"center`"/></w:pPr><w:r><w:rPr><w:sz w:val=`"18`"/></w:rPr><w:t xml:space=`"preserve`">Clipboard Shelf  </w:t></w:r><w:r><w:rPr><w:sz w:val=`"18`"/></w:rPr><w:fldChar w:fldCharType=`"begin`"/></w:r><w:r><w:rPr><w:sz w:val=`"18`"/></w:rPr><w:instrText>PAGE</w:instrText></w:r><w:r><w:rPr><w:sz w:val=`"18`"/></w:rPr><w:fldChar w:fldCharType=`"separate`"/></w:r><w:r><w:rPr><w:sz w:val=`"18`"/></w:rPr><w:t>1</w:t></w:r><w:r><w:rPr><w:sz w:val=`"18`"/></w:rPr><w:fldChar w:fldCharType=`"end`"/></w:r></w:p></w:ftr>")
    $writer.Close()
    Edit-Part '[Content_Types].xml' { param($t) $t -replace '</Types>', '<Override PartName="/word/footer9.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml"/></Types>' }
    Edit-Part 'word/_rels/document.xml.rels' { param($t) $t -replace '</Relationships>', '<Relationship Id="rIdFooter9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer" Target="footer9.xml"/></Relationships>' }
    Edit-Part 'word/document.xml' {
        param($t)
        $section = '<w:sectPr><w:footerReference xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" w:type="default" r:id="rIdFooter9"/><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1296" w:left="1440" w:header="720" w:footer="576" w:gutter="0"/></w:sectPr>'
        $t = [regex]::Replace($t, '(?s)<w:sectPr\b.*?</w:sectPr>|<w:sectPr\s*/>', '')
        # Keeps the rows of a table on one page.
        $t = [regex]::Replace($t, '(?s)<w:tbl>.*?</w:tbl>', {
            param($m) $last = $m.Value.LastIndexOf('<w:tr>')
            $m.Value.Substring(0, $last).Replace('<w:pStyle w:val="Compact" />', '<w:pStyle w:val="Compact" /><w:keepNext/>') + $m.Value.Substring($last)
        })
        $t -replace '</w:body>', "$section</w:body>"
    }
    $zip.Dispose()
    Copy-Item "$work\manual.docx" 'ClipboardShelf-Manual.docx' -Force
    Get-Item 'ClipboardShelf-Manual.docx'
} finally { if ($zip) { $zip.Dispose() }; Remove-Item -Recurse -Force $work }
