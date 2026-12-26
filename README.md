# RustyTasks

Windows' Task Manager in a native Rust window, with real glass.

![Processes in RustyTasks](docs/processes.png)

![Performance in RustyTasks](docs/performance.png)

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

## Credits

The look and the glass come from [rustyfiles](https://github.com/gelenmedya/rustyfiles) by Özer Güzel (gelenmedya), MIT, see `LICENSE-rustyfiles`.

## License

MIT, see [LICENSE](LICENSE). Not made or endorsed by Microsoft.
