# Clipboard Shelf

A small, portable Windows app that stores text snippets you choose to save and pastes them on demand. Think of it as a labeled spice rack.

It is not a clipboard manager. It never watches or records what you copy.

Read the [user manual](docs/ClipboardShelf-Manual.docx) (Word) or see what changed in [CHANGELOG.txt](CHANGELOG.txt).

![The panel](docs/images/panel.png)

## Run

- `ClipboardShelf.exe` shows the panel. Type to search, press Enter to copy. Then the app closes and you press Ctrl+V.
- `ClipboardShelf.exe --tray` waits by the clock. Double-click the icon to open the panel. Right-click it for the menu. Enter pastes into the window you were using.

To keep it by the clock, turn on "Stay in the system tray" in Settings. The minimize button puts the panel in the taskbar, with or without the tray.

| Keys | What they do |
|---|---|
| Ctrl+Alt+Space | Open the panel, from any program |
| Ctrl+Alt+A | Save the text on the clipboard as a snippet, from any program |
| Ctrl+Alt+N | New snippet, from any program |
| Ctrl+E, Ctrl+D, Ctrl+P | Edit, delete, pin (in the panel) |
| Ctrl+Shift+C | Copy without pasting (in the panel) |

The first three need the app in the tray. You can change every key in Settings and give any snippet its own hotkey in the editor. If another program already uses a combination, Settings marks it "(taken)".

## Add from the clipboard

Copy some text, then press Ctrl+Alt+A, or choose "Add from clipboard" in the tray menu or the panel. The app reads the clipboard at that moment only. The first line becomes the title and the group is "Inbox". It adds nothing, and says why, if there is no text, if you already have exactly this text, or if a program such as a password manager marked the text as private.

## Blanks

Write a name in braces, such as `Dear {name}, see you on {date}`. The app asks for each blank before it pastes. `{date}` starts with today's date.

- A name starts with a letter and can hold letters, digits, spaces, `_` and `-`. All other braces are ordinary text.
- `{{name}}` pastes `{name}`.
- "Has blanks" in the editor turns this off for a snippet, for example for program code. It is off for text added from the clipboard, and for snippets from v1.4 and older that already had such braces.

## Groups

Type a group in the editor or pick one you already use. The list at the top of the panel shows one group at a time.

## Encryption

Encryption is off at first. Turn it on in Settings. Think of it as putting the spice rack in a safe: the password opens the safe, and the recovery key is the spare key.

1. Choose a password of at least 8 characters.
2. Write down the recovery key and keep it away from the computer. It is shown only once.

**If you lose both the password and the recovery key, nobody can open your snippets again.**

After that, the app asks for the password when it needs your snippets. It locks again when you choose Lock in the tray menu, when Windows locks or sleeps, when you exit, and after 10 minutes without use. You can change the minutes in Settings. If you were typing in the editor, your text is kept encrypted in memory and comes back after you unlock.

What is encrypted: titles, text, groups and pins, in the file and its backup.

What is not:

- Settings, hotkeys, and the number and rough size of your snippets. The app needs the first two before you unlock.
- Text on the clipboard while you paste it. The app asks Windows to keep it out of the clipboard history and off your other devices, but other clipboard programs may ignore that.
- Copies made before you turned encryption on, such as synced folders, backups or deleted files that recovery tools can still find.
- Some text in the computer's memory. The app wipes the key and its own copies when it locks, but Windows' own text boxes can leave traces. After turning encryption on, exit the app once to clear what it read before.

The method is Argon2id for the password and XChaCha20-Poly1305 for the data, both from the RustCrypto libraries.

## Import and export

Both are in Settings and in the tray menu. Export writes all snippets to one JSON file, with or without your settings, encrypted or plain, and warns before plain. Import adds the snippets you do not have yet. If the file has settings that differ from yours, it asks before replacing them.

## Where things are kept

"Start with Windows" is off at first. It writes one registry entry for your account, and turning it off removes the entry.

Snippets and settings are saved in `snippets.json` beside the exe, with a backup in `snippets.json.bak`. Without encryption both are plain text. Keep passwords in a password manager either way.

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
- `smoke-hotkeys.ps1` checks hotkeys and Settings with real key presses. It also takes over the clipboard, then puts it back.
- `smoke-clipboard.ps1` checks adding from the clipboard, blanks and groups. It also takes over the clipboard, then puts it back.
- `smoke-encryption.ps1` checks passwords, the recovery key and locking. It also takes over the clipboard, then puts it back. With `-Idle` it checks the lock after a minute without use.
- `smoke-transfer.ps1` checks import and export. It also takes over the clipboard, then puts it back.
- `trace-growth.ps1` counts the memory blocks that opening a window many times leaves behind.
- `manual.ps1` builds the Word manual from `docs/manual.md`. It needs Pandoc.
- `measure.ps1` reads idle memory and CPU, before and after 100 open and close cycles. With `-Encrypted` it turns encryption on first.
- `package.ps1` makes the delivery zip.
- `make-icon.ps1` redraws the icon.

## License

[MIT](LICENSE)
