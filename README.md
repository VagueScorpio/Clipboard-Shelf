# Clipboard Shelf

A small, portable Windows app that stores text snippets you choose to save and pastes them on demand. Think of it as a labeled spice rack.

It is not a clipboard manager. It never watches or records what you copy.

**Status: early development.** v1.3 stores, searches and pastes snippets. Hotkeys and Settings come next. See [CHANGELOG.txt](CHANGELOG.txt).

## Run

- `ClipboardShelf.exe` shows the panel. Type to search, press Enter to copy. Then the app closes and you press Ctrl+V.
- `ClipboardShelf.exe --tray` waits by the clock. Double-click the icon to open the panel. Right-click it for the menu. Enter pastes into the window you were using.

Snippets are saved in `snippets.json` beside the exe, with a backup in `snippets.json.bak`. Both are plain text, so keep passwords in a password manager instead.

It needs no installer or admin rights. The exe is not code-signed, so Windows SmartScreen may warn you the first time.

## Build

You need Rust and the Visual Studio C++ build tools with a Windows SDK.

```powershell
cargo build --release
cargo test
```

Scripts in `tools` (they use the release exe):

- `smoke.ps1` checks starting, handing over and exiting.
- `smoke-snippets.ps1` checks adding, changing, saving and recovering snippets.
- `smoke-paste.ps1` checks searching, copying and pasting. It takes over the clipboard for a few seconds, then puts it back.
- `measure.ps1` reads idle memory and CPU, before and after 100 open and close cycles.
- `package.ps1` makes the delivery zip.
- `make-icon.ps1` redraws the icon.

## License

[MIT](LICENSE)
