mod actions;
mod advice;
mod app_report;
mod apps;
mod backup_report;
mod baseline;
mod catalog;
mod catalog_path;
mod cleanup_report;
mod console;
mod debloat;
mod debloat_report;
mod dns_report;
mod driver_model;
mod engine;
mod events;
mod explorer;
mod file_report;
mod frames;
mod games;
mod gpu_counter;
mod health_report;
mod installed_report;
mod interfaces;
mod inventory;
mod journal_report;
mod library;
mod maintenance;
mod network;
mod overview;
mod path;
mod power_report;
mod profiles;
mod recovery;
mod scheduled;
mod security_report;
mod sensor_sources;
mod sensors;
mod shell_refresh;
mod startup;
mod startup_report;
mod storage;
mod system;
mod thermals;
mod tweak_report;
mod upgrade_report;
mod version;
mod wmi;

const HELP: &str = r#"WinOpt • Windows x64

  winopt overview [--apps] --json
  winopt list | validate | audit [--catalog ad,...] [--only id,...] [--details | --json]
  winopt apply [--catalog ad,...] [--only id,...] [--dry-run] [--yes]
               [--no-restore-point] [--restart-explorer]
  winopt journals [--json] [--journal dosya]
  winopt revert [--journal dosya] [--dry-run] [--expected SHA256] [--snapshot new|SHA256] [--yes] [--restart-explorer]
  winopt hardware [--json] | measure | monitor | health | drivers | traffic | battery [--json] | security [--json]
  winopt lab baseline|history|power [--json]
  winopt startup | services [--only ad,...] [--details] | --editable | --json
  winopt startup --enable AD | --disable AD [--dry-run] [--yes]
  winopt services --manual AD | --auto AD | --delayed-auto AD | --disable AD [--dry-run] [--yes]
  winopt storage [--details | --json] [--browsers] | --history | --large dizin | --duplicates dizin
  winopt debloat [--only ad,...] | --profiles | --profile ad | --history
  winopt debloat --profile ad --remove --dry-run | --yes
  winopt storage --clean --dry-run | --yes
  winopt bench [--rounds 1-10] [--no-ping] [--save] [--json] | --history [--json] | --quality
  winopt apps help
  winopt analysis [auto|oyun|gelistirici|gizlilik] [--json | --brief --json]
  winopt health --json [--days 1|7|30]
  winopt health [--days 1|7|30] [--filter critical|system|crash|hang] [--search metin]
  winopt lab baseline|history|game-load|game-check|cpu30|cpu60|boot|disk|power|thermal|quality|ipv4|ipv6|idle|download|upload
  winopt maintenance check|scan|verify | repair-image --yes | repair-files --yes
  winopt recovery points [--json] | enable --yes | point --yes | wizard --yes
  winopt drivers [--json] | --scan [--json] | --cached [--json]
  winopt drivers --export INF [KLASÖR] --yes | --install GUID:REV --yes
  winopt traffic --watch|--sample|--save [bağdaştırıcı]
  winopt storage --large DİZİN | --duplicates DİZİN [--min-mib N] [--json | --export DOSYA.csv]
  winopt storage --map DİZİN --json | --clean --days 7|14|30 [--only ID,...] --dry-run|--yes
  winopt bench --export DOSYA.json | --clear-history --yes
  winopt frames dosya.csv | --history | --processes | --capture PID [--started FILETIME] --yes
  winopt frames --json --processes
  winopt frames --import dosya.csv | --compare 1,2 | --export dosya.txt
  winopt games --profiles | --save EXE gaming|competitive --yes | --forget EXE --yes
  winopt games --watch EXE --yes | --status | --stop --yes | --recover --yes | --check | --load
  winopt games --watch-once EXE gaming|competitive --yes
  winopt games [--json | --gpu DOSYA 0|1|2 --dry-run | --yes] [--snapshot new|SHA256]
  winopt audit --catalog gaming --game-exe DOSYA [--json]
  winopt apply --catalog gaming --game-exe DOSYA --only gaming.gpu.2 [--dry-run | --yes]
  winopt profiles list | recommend | preview AD | apply AD --yes
  winopt profiles export DOSYA [AD] | preview-import DOSYA | import DOSYA --yes
  winopt profiles backup [DOSYA] | backups [--json] | diff DOSYA [--json]
  winopt profiles restore DOSYA [--expected SHA256] --yes
  winopt path [enable|disable --yes]

Katalog ve kayıt dizinlerini --catalog-dir ve --journal-dir ile seçebilirsiniz."#;

fn dispatch(cmd: &str, args: &[String]) -> Result<(), String> {
    match cmd {
        "" | "help" | "-h" | "--help" => {
            println!("{HELP}");
            Ok(())
        }
        "list" | "validate" => catalog::run(cmd, args),
        "audit" | "apply" | "journals" | "revert" => engine::run(cmd, args),
        "overview" if args == ["--json"] => engine::overview(),
        "overview" if args == ["--apps", "--json"] => apps::overview(),
        "apps" => apps::run(args),
        "debloat" => debloat::run(args),
        "storage" => storage::run(args),
        "bench" => network::run(args),
        "frames" => frames::run(args),
        "games" => games::run(args),
        "profiles" => profiles::run(args),
        "path" => path::run(args),
        "sensor-data" if args.is_empty() => sensors::data(),
        "analysis" | "lab" | "recovery" | "maintenance" => system::run(cmd, args),
        "services" | "startup" if args == ["--json"] => startup::report(cmd),
        "services" | "startup" if args == ["--editable"] => startup::editable(cmd),
        "services" | "startup"
            if args.iter().any(|s| {
                matches!(
                    s.as_str(),
                    "--enable" | "--disable" | "--manual" | "--auto" | "--delayed-auto"
                )
            }) =>
        {
            startup::run(cmd, args)
        }
        "hardware" | "measure" | "startup" | "services" | "monitor" | "health" | "drivers"
        | "traffic" | "battery" | "security" | "updates" => system::run(cmd, args),
        _ => Err(format!("Bilinmeyen komut: {cmd}")),
    }
}
// The original CLI also allows options before the command. Skip their values
// explicitly so a path or filter named "apply" never becomes a command.
fn command(args: &mut Vec<String>) -> Result<String, String> {
    let mut index = 0;
    while let Some(arg) = args.get(index) {
        match arg.as_str() {
            "--catalog" | "--only" | "--profile" | "--journal" | "--catalog-dir"
            | "--journal-dir" | "--rounds" => {
                if args
                    .get(index + 1)
                    .is_none_or(|v| v.starts_with('-') || v.trim().is_empty())
                {
                    return Err(format!("{arg} seçeneği bir değer bekliyor."));
                }
                index += 2;
            }
            "--details" | "--history" | "--profiles" | "--browsers" | "--dry-run" | "--yes"
            | "-y" | "--no-restore-point" | "--restart-explorer" | "--no-ping" => index += 1,
            _ => break,
        }
    }
    if index == args.len() && index > 0 {
        return Err("Bilinmeyen komut veya eksik komut adı.".into());
    }
    let cmd = if args.is_empty() {
        String::new()
    } else {
        args.remove(index).to_ascii_lowercase()
    };
    if index > 0
        && !matches!(
            cmd.as_str(),
            "list"
                | "validate"
                | "audit"
                | "apply"
                | "revert"
                | "journals"
                | "startup"
                | "services"
                | "storage"
                | "debloat"
                | "bench"
                | "help"
                | "-h"
                | "--help"
        )
    {
        return Err(format!("Bilinmeyen komut veya seçenek sırası: {cmd}"));
    }
    if cmd == "debloat"
        && args.len() > 2
        && args.len().is_multiple_of(2)
        && args.as_chunks::<2>().0.iter().all(|pair| {
            pair[0] == "--only" && !pair[1].starts_with('-') && !pair[1].trim().is_empty()
        })
    {
        let names = args
            .iter()
            .skip(1)
            .step_by(2)
            .cloned()
            .collect::<Vec<_>>()
            .join(",");
        *args = vec!["--only".into(), names];
    }
    Ok(cmd)
}
fn main() {
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    let cmd = command(&mut args).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(64)
    });
    if let Err(e) = dispatch(&cmd, &args) {
        eprintln!("{e}");
        std::process::exit(if e == apps::CANCELLED {
            130
        } else if e.starts_with("Bilinmeyen") || e.contains("seçenek") {
            64
        } else if matches!(cmd.as_str(), "validate" | "list") {
            2
        } else {
            3
        });
    }
}
