# RustyTasks: a Task Manager for Windows 11, written in Rust

RustyTasks is a free, open-source alternative to the Windows Task Manager. It is a native Rust app with a real glass look, laid out like the original: processes, performance graphs, app history, startup apps, users, details and services.

![RustyTasks showing running processes with CPU, memory, disk, network and GPU use on Windows 11](docs/processes.png)

![RustyTasks performance page with a CPU usage graph, memory, disks and network](docs/performance.png)

## Download

Get `rustytasks-windows-x64.zip` from the [latest release](https://github.com/ximmo77/rustytasks/releases/latest), unpack it and start `rustytasks.exe`. There is nothing to install. The program is not signed, so Windows may warn at the first start.

## What it does

- **Processes**: apps, background and Windows processes, in groups or not, filtered by kind; 12 columns to choose from, memory, disk and network in percent too; windows and services of each; drag a heading to move the column, its edge to make it wider or narrower, double-click the edge to fit it (on every page that is a list)
- **Performance**: a minute of history for processor (whole or per logical processor), memory, disks, network and graphics cards
- **App history**: network use of the last 30 days
- **Startup apps**: turn them on and off
- **Users**, **Details** (21 columns, right-click a heading to choose), **Services** (start, stop, restart)
- End tasks and process trees, efficiency mode, priority, processor affinity, run a new task

At the first start it takes over columns, sorting and percent values from Windows' Task Manager; its file is only read. The window opens in the size it was closed in.

Optional: opens with Ctrl+Shift+Esc or keys of your choice, entry in the Start menu. Both are off at first, and turning them off removes everything again.

Left out: memory dumps, wait-chain analysis and UAC virtualisation. The start-up impact, processes of Windows and services need administrator rights.

The app makes no network connections; "Search online" opens the browser.

## Build

Windows 11 and a current Rust with the MSVC tools: `cargo build --release -p rustytasks`. `rustytasks.exe performance` opens a page directly.

## Questions

**Can it replace the Windows Task Manager?** Yes, if you want: turn it on in the settings and Ctrl+Shift+Esc, or keys of your choice, open RustyTasks. Windows' own Task Manager stays installed, and turning the switch off brings it back.

**Is there a download?** Yes, under [Releases](https://github.com/ximmo77/rustytasks/releases/latest). You can also build it yourself, see above.

**Does it need administrator rights?** No. Only some things do, such as the start-up impact, processes of Windows and services.

**Does it send any data?** No. The app makes no network connections.

**Which Windows and languages?** Windows 11, in English and German.

## Auf Deutsch

RustyTasks ist eine kostenlose Open-Source-Alternative zum Task-Manager von Windows 11, geschrieben in Rust: Prozesse, Leistung, App-Verlauf, Autostart-Apps, Benutzer, Details und Dienste, auf Deutsch und Englisch.

## See also

[RustySettings](https://github.com/ximmo77/rustysettings): the Windows 11 Settings app, rewritten in Rust in the same style.

## Credits

The look and the glass come from [rustyfiles](https://github.com/gelenmedya/rustyfiles) by Özer Güzel (gelenmedya), MIT, see `LICENSE-rustyfiles`.

## License

MIT, see [LICENSE](LICENSE). Not made or endorsed by Microsoft.
