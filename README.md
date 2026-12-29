# Kanso

A calm, private desktop web browser written in Rust on top of
[Servo](https://servo.org).

> [!WARNING]
> **Kanso is experimental and made for educational purposes only. I do not
> recommend using it as your own browser.** It is unfinished, it has had no
> security audit, and Servo itself is still in development. Do not trust it
> with passwords, payments or anything you care about.

## Build

You need Rust 1.95 or later, a C++ toolchain and, on Windows, LLVM.

```powershell
cargo run
```

LLVM is found by itself in its standard folder. Set `LIBCLANG_PATH` only if it
is somewhere else, and always spell it the same way: a change recompiles the
JavaScript engine.

The first build compiles all of Servo: several minutes and about 6 GB in
`target`. After that only Kanso itself is compiled: seconds on an SSD, minutes
on a hard disk. If the project is on a hard disk, set `CARGO_TARGET_DIR` to a
folder on an SSD. Changing the linker in `.cargo/config.toml` or the features
of `servo` starts it all again.

## Shortcuts

| Keys | Action |
| --- | --- |
| Ctrl+L | Search or enter an address in this tab |
| Ctrl+T | The same, in a new tab |
| Ctrl+W | Close the tab |
| Ctrl+Tab, Ctrl+Shift+Tab | Next, previous tab |
| Alt+Left, Alt+Right | Back, forward |
| Ctrl+R, F5 | Reload |
| Ctrl++, Ctrl+-, Ctrl+0 | Page zoom |
| Ctrl+B | Show or hide the sidebar |
| Ctrl+Shift+B | Compact mode: the sidebar slides in at the left edge |
| Ctrl+Shift+E | Split view |

On a Mac, Cmd takes the place of Ctrl.

## Blocking ads and trackers

Click the shield at the top of the sidebar, then "Download the filter lists".
Kanso never does this by itself. It gets [EasyList and
EasyPrivacy](https://easylist.to) and five lists of [uBlock
Origin](https://github.com/uBlockOrigin/uAssets), about 2 MB, and keeps them on
disk. They are only updated when you click "Update the filter lists".

The same menu turns blocking off for one site or everywhere, and tells how many
requests of the page were refused. Matching is done by Brave's
[`adblock`](https://github.com/brave/adblock-rust) crate.

What works: refusing requests, a notice in place of harmful pages, and hiding
what is left of the ads with style sheets. What does not, compared to uBlock
Origin: scriptlets (`##+js`), so ads built into a site's own player stay;
filters that need a script in the page (`:has-text()` and the like);
replacement resources (`$redirect`), `$csp` and `$removeparam`.

## Layout

```text
src/
  main.rs            start, single instance, change of workspace
  app.rs             window, event loop, the only place that changes the state
  shortcuts.rs       keys -> commands
  theme.rs           palette, egui styles, system light and dark
  state/             plain data, no Servo and no egui
    mod.rs           BrowserState, preferences
    workspace.rs     Workspace, Tab, Split
    blocking.rs      where ads and trackers are blocked
    store.rs         files, atomic saving, instance lock
  ui/                reads the state, answers with `Command`s
    mod.rs           Command, Chrome
    sidebar.rs       vertical tabs, workspaces, compact mode
    command_bar.rs   floating address and search bar
    shield.rs        menu for ads and trackers
    viewport.rs      one or two pages
    icons.rs         drawn icons
  engine/            the only part that talks to Servo
    mod.rs           pages, painting, waking the event loop
    delegate.rs      Servo's callbacks
    shield.rs        applies the filter lists to pages
    input.rs         winit input -> Servo input
  net/               decisions about addresses
    https_only.rs    http -> https
    address.rs       what was typed -> page or search
    blocker/
      mod.rs         is this request blocked, what does this page hide
      lists.rs       download, files on disk
      prepare.rs     list text -> blocker
```

Next: `net/trackers.rs` (the local tracker heuristics), called from
`engine/shield.rs`.

## Privacy

- No telemetry, no crash reports, no update checks. At startup only the tabs
  on screen are loaded; the others wait until you open them. The filter lists
  are the only thing Kanso ever downloads for itself, when you ask for it.
- HTTPS only, for navigations, redirects, frames and subresources, without
  fallback. `localhost`, loopback addresses and `.onion` are the exceptions.
- Every workspace has its own folder for cookies, logins and storage. Servo has
  one cookie jar per process, so Kanso restarts itself to change workspace, and
  pages load again.
- Permissions (camera, location, notifications...) are always refused for now.
- WebGPU, WebXR, Bluetooth, gamepad, geolocation and the devtools server are
  not compiled in.
- Open tabs are stored as plain text in `state.json`, in your local application
  data folder. Set `KANSO_HOME` to put everything elsewhere.

## Not there yet

Page dialogs and drop-down lists, file pickers, downloads,
audio and video, page context menus, input methods for Asian languages in
pages, favicons.

## License

MPL-2.0, like Servo.
