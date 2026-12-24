---
title: Clipboard Shelf
subtitle: User manual for version 1.9
---

Clipboard Shelf keeps pieces of text that you use often, and pastes them when you ask. Think of a labeled spice rack: you put the jars on it yourself, and you take one when you need it.

It is **not** a clipboard manager. It never watches or records what you copy. It looks at the clipboard only when you tell it to.

It works offline and sends nothing anywhere.

**In this manual**

1. [Start the app](#start-the-app)
2. [Add and change snippets](#add-and-change-snippets)
3. [Find and paste](#find-and-paste)
4. [Add from the clipboard](#add-from-the-clipboard)
5. [Fill-in blanks](#fill-in-blanks)
6. [Hotkeys](#hotkeys)
7. [Settings](#settings)
8. [Encryption](#encryption)
9. [Import and export](#import-and-export)
10. [Your files and backups](#your-files-and-backups)
11. [When something goes wrong](#when-something-goes-wrong)
12. [Remove the app](#remove-the-app)

# Start the app

There is nothing to install. Put `ClipboardShelf.exe` in a folder of its own, for example `D:\Clipboard Shelf` or a folder on a USB stick, and double-click it. It needs Windows 10 or 11 and no administrator rights.

The app is not code-signed, so Windows may show "Windows protected your PC" the first time. If you downloaded it from the project's GitHub page, choose **More info**, then **Run anyway**.

The app can run in two ways.

| | Open as needed (at first) | Stay in the system tray |
|---|---|---|
| What happens | The panel opens, you choose a snippet, the app copies it and closes. | The app waits by the clock until you call it. |
| Pasting | You press Ctrl+V yourself. | The app pastes for you. |
| Hotkeys | Only a Windows shortcut key, see below. | They work in every program. |
| Memory while waiting | None. | Under 3 MB. |

To switch, open **Settings** and turn on **Stay in the system tray**.

## In the tray

Double-click the icon by the clock to open the panel. If you don't see it, click the small arrow beside the clock. Right-click it for the menu:

- **Open** shows the panel.
- **Add from clipboard** saves the text on the clipboard.
- **Settings** opens the settings.
- **Import** and **Export** read and write a file with your snippets, see [Import and export](#import-and-export).
- **Pause hotkeys** turns this app's hotkeys off until you choose it again.
- **Lock** appears while encryption is on and unlocked.
- **Exit** closes the app.

Closing the panel does not end the app in this mode.

## Minimize the panel

The button with the short line at the top right puts the panel in the taskbar. Click it there to bring it back. The search box keeps what you typed. This works with and without the tray.

- The panel is still open while it is minimized. Choosing a snippet pastes into the window you used last, then closes the panel as usual.
- Minimizing is not locking. With encryption on, the app locks after the time without use, also when it is minimized.

## A key for open-as-needed mode

Without the tray, Windows itself can start the app with a key combination:

1. Right-click `ClipboardShelf.exe` and choose **Show more options**, then **Send to**, then **Desktop (create shortcut)**.
2. Right-click the new shortcut on the desktop and choose **Properties**.
3. Click the **Shortcut key** box and press the keys, for example Ctrl+Alt+S.
4. Choose **OK**.

This works while the shortcut is on the desktop or in the Start menu.

# Add and change snippets

![The panel](images/panel.png){width=4.6in}

Choose **Add** in the panel. Only the text is required.

![The editor](images/editor.png){width=3.7in}

| Field | What it is for |
|-----|---------------|
| Title | The name in the list. Leave it empty to use the first line of the text. |
| Group | A label such as "Mail". Type a new one or pick one that you already use. |
| Hotkey | Keys that paste this snippet from any program. Works in the tray. |
| Text | What gets pasted, exactly as you type it. |
| Has blanks | See [Fill-in blanks](#fill-in-blanks). |
| Pin to the top | Keeps the snippet at the top, marked with a star. |

The other buttons work on the chosen snippet: **Edit**, **Duplicate** and **Delete**. **Undo delete** brings back the last deleted snippet, and then the ones before it. It works until you close the panel.

Every change is saved at once.

# Find and paste

1. Click where the text should go.
2. Open the panel.
3. Type a few letters. The app searches titles, text and groups. All words that you type must match, in any order.
4. Choose with the arrow keys and press **Enter**, or double-click.

**Esc** closes the panel. The list at the top right shows one group at a time.

In the tray, the app returns to your window and pastes. Without the tray, it copies the text and closes, and you press Ctrl+V.

Windows does not let ordinary programs paste into programs that run as administrator. Then the text waits on the clipboard, a message tells you so, and you press Ctrl+V yourself.

# Add from the clipboard

Copy some text in any program. Then press **Ctrl+Alt+A**, or choose **Add from clipboard** in the tray menu or the panel.

The text is saved at once in the group "Inbox". Its first line becomes the title. You can change both later.

Nothing is added, and the app says why, if:

- there is no text on the clipboard,
- you already have a snippet with exactly this text,
- the program you copied from marked the text as private, as password managers do,
- another program keeps the clipboard busy.

# Fill-in blanks

A blank is like an empty line on a paper form. Write a name in braces:

> Dear {first name}, see you on {date}.

Before pasting, the app asks for each blank.

![Filling in a blank](images/blanks.png){width=3.7in}

- The same blank is asked only once, even if it appears several times.
- `{date}` starts with today's date.
- To paste real braces, double them: `{{name}}` becomes `{name}`.
- A name starts with a letter and has only letters, digits, spaces, `_` and `-`. All other braces stay as they are.
- For text with many braces, such as program code, turn off **Has blanks** in the editor. It is already off for text that was added from the clipboard.

# Hotkeys

The first three work in every program while the app is in the tray. The others work in the panel.

| Keys at first | What they do |
|---|---|
| Ctrl+Alt+Space | Open the panel |
| Ctrl+Alt+A | Add from the clipboard |
| Ctrl+Alt+N | New snippet |
| Ctrl+E | Edit |
| Ctrl+D | Delete |
| Ctrl+P | Pin or unpin |
| Ctrl+Shift+C | Copy without pasting |

To change one, open **Settings**, click its box and press the new keys. Backspace clears the box. **Default keys** brings back the first ones.

- If a box says "(taken)", another program or Windows uses those keys. Choose others.
- If nothing appears when you press the keys, another program catches them first.
- On many keyboards, **AltGr** counts as Ctrl+Alt. If you type a letter with AltGr, such as ą or €, don't use Ctrl+Alt with that letter.

# Settings

![Settings](images/settings.png){width=4.1in}

- **Stay in the system tray** keeps the app ready, see [Start the app](#start-the-app).
- **Start with Windows** starts it when you sign in. This writes one entry in the Windows registry, outside the app's folder. Turning it off removes the entry. If you move the app to another folder, turn this off and on again.
- **Paste it into the last window** or **Copy it only** decides what choosing a snippet does.
- **Put the earlier clipboard text back** restores the text that was on the clipboard before, one second after a paste. Pictures and files are not restored.
- **Encryption** and **Lock after** are explained next. **Import** and **Export** come after that.

Changes count when you choose **Save**. The encryption, import and export buttons work at once.

# Encryption

At first, your snippets are saved as **plain text**. Anyone who can open the file can read them.

Encryption puts the spice rack in a safe. The password opens the safe. The recovery key is the spare key.

Even with encryption, a password manager is the better place for passwords.

## Turn it on

1. Open **Settings** and choose **Turn on encryption**.
2. Type a new password twice. It needs at least 8 characters. Several words are best.
3. Write down the recovery key, or print it. Keep it away from this computer. It is shown only this once.
4. Choose **I saved it**.

![The recovery key](images/spare-key.png){width=4.3in}

> **Warning:** if you lose both the password and the recovery key, nobody can open your snippets again. There is no other way in.

After turning it on, exit the app once. That clears the readable text it had loaded before.

## Unlock and lock

The app asks for the password when something needs your snippets, such as opening the panel or pressing a snippet's hotkey. After that it stays unlocked until it locks again:

- when you choose **Lock** in the tray menu,
- when Windows locks or the computer sleeps,
- when you exit the app,
- after 10 minutes without use. Change the number in Settings. 0 means never.

Without the tray, the app asks each time you start it.

If it locks while you are typing a snippet, your text is kept, encrypted, until you unlock. If you exit first, the text is lost, and the app warns you.

**Forgot the password?** Choose **Use recovery key** in the password window. Then you can choose a new password. The recovery key stays the same.

## What is not encrypted

- Settings, hotkeys, and the number and rough size of your snippets.
- Text on the clipboard while you paste. The app asks Windows to keep it out of the clipboard history and off your other devices. Other clipboard programs may ignore that.
- Copies from before, such as synced folders, other backups, or deleted files that recovery tools can still find.
- Traces in the computer's memory that Windows' own text boxes can leave.

## Turn it off

Choose **Turn off encryption** in Settings and type the password. The snippets are plain text again.

# Import and export

## Export

**Export** in Settings writes all your snippets to one file, for a backup or another computer. It is also in the tray menu. The file is a `.json` file, a common text format.

First, the app asks what to include:

- **Yes.** Snippets and settings: your options and the keys for each action. Choose this to move to another PC.
- **No.** Only the snippets.

**Start with Windows** is never in the file, because it belongs to one PC. Turn it on again there. The settings stay readable, even in an encrypted file.

Then it asks whether to encrypt the file:

- **Yes.** If encryption is on, the file opens with the password and recovery key that you use now, also if you change the password later. If it is off, you choose a password for the file and get a recovery key for it.
- **No.** The file is plain text, like a postcard. Anyone who finds it can read it. The app warns you first.

## Import

**Import**, in Settings or the tray menu, adds the snippets from such a file. It asks for the file's password if there is one, and tells you how many snippets are new before it adds them.

- Your own snippets stay as they are.
- If the file has settings that differ from yours, the app asks. **Yes** replaces your settings. **No** adds only the snippets.
- A snippet with the same title, text and group as one of yours is left out.
- A hotkey is left out if you already use its keys.

You can also import a `snippets.json` file from another copy of the app.

Newer versions can read files from older ones. An older version may refuse a file from a newer one, and then changes nothing.

You don't need export to update the app, see [Your files and backups](#your-files-and-backups). It is still a good moment for a backup.

# Your files and backups

Everything is in the app's own folder:

| File | What it is |
|------|---------|
| `ClipboardShelf.exe` | The app |
| `snippets.json` | Your snippets and settings |
| `snippets.json.bak` | The version before the last change |
| `snippets.damaged-….json` | A damaged file that was kept, if there ever was one |

To move the app or update it, exit it first. To move, copy the whole folder. To update, replace only the exe. A newer version can open older files, but an older version may not open newer ones.

If the app can't save in its own folder, it asks you for another one. It remembers your choice in `%LOCALAPPDATA%\ClipboardShelf\folder.txt`.

# When something goes wrong

| What you see | What to do |
|--------|------------|
| A hotkey does nothing | Check that the app is in the tray and that **Pause hotkeys** is off. Then look for "(taken)" in Settings. |
| The text is not pasted | Press Ctrl+V. The other program may run as administrator. |
| "snippets.json is damaged" | Choose **Yes** to use the backup. The damaged file is kept under a new name. |
| "Another program changed or removed snippets.json" | Copy the text you want to keep. Close the app and open it again. |
| "These snippets were saved by a newer version" | Use the newer version of the app. |
| "Clipboard Shelf is already running but did not answer" | Close it in Task Manager, then start it again. |
| The clipboard could not be used | Another program is using it. Try again. |

# Remove the app

1. If **Start with Windows** is on, turn it off in Settings and choose **Save**.
2. Export your snippets if you want to keep them.
3. Exit the app and delete its folder.
4. If you ever chose another folder for your snippets, delete that folder and `%LOCALAPPDATA%\ClipboardShelf` too.

Clipboard Shelf is free under the MIT License.
