# Browser combinations that cannot be forwarded

The client captures physical key positions and sends them to the host, but no
browser lets a page consume every combination. The client names what it cannot
forward in the session footer instead of dropping it silently.

## Reliably forwarded

- Letters, digits, punctuation, Enter, Tab, Backspace, arrows, Delete, Home,
  End, Page Up/Down, and all modifiers.
- Host shortcuts that the browser does not claim and that the operating system
  does not intercept.

## Not forwarded

| Combination | Blocked by |
|---|---|
| `Ctrl+W`, `Ctrl+Shift+W` | Browser closes the tab |
| `Ctrl+T`, `Ctrl+N`, `Ctrl+Shift+N` | Browser opens a tab or window |
| `Ctrl+Shift+T` | Browser reopens a tab |
| `Ctrl+Tab`, `Ctrl+Shift+Tab`, `Ctrl+1`…`9` | Browser switches tabs |
| `F6`, `Ctrl+L`, `Alt+D` | Browser focuses the address bar |
| `F11` | Browser toggles fullscreen before the page sees it |
| `Alt+F4` | Window manager closes the window (Linux/Windows) |
| `Super`/`Meta` combinations | Compositor shortcuts (Linux), Start menu (Windows) |
| `Cmd+W`, `Cmd+Q`, `Cmd+Tab` | macOS application shortcuts |
| `Ctrl+Alt+Del` | Windows secure attention, not visible to applications |

Even with the Keyboard Lock API (`Ctrl+W` is releasable on some Chromium
builds), the browser keeps a non-overridable core, and the OS keeps its own.

## Browser support for keyboard capture

| Browser | Status |
|---|---|
| Chrome, Edge, Chromium, Brave | Keyboard Lock API available over HTTPS and `localhost`; the client can request it on approval |
| Firefox | No Keyboard Lock API; focus loss and browser shortcuts interrupt input |
| Safari | No Keyboard Lock API; `Cmd` combinations stay with the OS |

The client does not pretend otherwise: the footer always lists the reserved
combinations, and input stops when the browser takes focus back.
