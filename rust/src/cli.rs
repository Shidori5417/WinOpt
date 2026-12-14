mod actions;
mod advice;
mod app_report;
mod apps;
mod backup_report;
mod baseline;
mod catalog;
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
mod startup;
mod startup_report;
mod storage;
mod system;
mod thermals;
mod upgrade_report;
mod version;
mod wmi;

const HELP: &str = r#"WinOpt • Windows x64

  winopt overview [--apps] --json
  winopt list | validate | audit [--catalog ad,...] [--only id,...] [--details]
  winopt apply [--catalog ad,...] [--only id,...] [--dry-run] [--yes]
               [--no-restore-point] [--restart-explorer]
  winopt journals [--json] [--journal dosya]
  winopt revert [--journal dosya] [--dry-run] [--expected SHA256] [--yes] [--restart-explorer]
  winopt hardware [--json] | measure | monitor | health | drivers | traffic | battery [--json] | security [--json]
  winopt lab baseline|history|power [--json]
  winopt startup | services [--only ad,...] [--details] | --editable | --json
  winopt startup --enable AD | --disable AD [--dry-run] [--yes]
  winopt services --manual AD | --auto AD | --disable AD [--dry-run] [--yes]
  winopt storage [--details | --json] [--browsers] | --history | --large dizin | --duplicates dizin
  winopt debloat [--only ad,...] | --profiles | --profile ad | --history
  winopt debloat --profile ad --remove --dry-run | --yes
  winopt storage --clean --dry-run | --yes
  winopt bench [--rounds 1-10] [--no-ping] [--save] [--json] | --history [--json] | --quality
  winopt apps help
  winopt analysis [auto|oyun|gelistirici|gizlilik] [--json]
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
  winopt frames dosya.csv | --history | --processes | --capture PID --yes
  winopt frames --import dosya.csv | --compare 1,2 | --export dosya.txt
  winopt games --profiles | --save EXE gaming|competitive --yes | --forget EXE --yes
  winopt games --watch EXE --yes | --status | --stop --yes | --recover --yes | --check | --load
  winopt games [--json | --gpu DOSYA 0|1|2 --dry-run | --yes]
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
                matches!(s.as_str(), "--enable" | "--disable" | "--manual" | "--auto")
            }) =>
        {
            startup::run(cmd, args)
        }
        "hardware" | "measure" | "startup" | "services" | "monitor" | "health" | "drivers"
        | "traffic" | "battery" | "security" | "updates" => system::run(cmd, args),
        _ => Err(format!("Bilinmeyen komut: {cmd}")),
    }
}
fn main() {
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    let cmd = if args.is_empty() {
        String::new()
    } else {
        args.remove(0).to_ascii_lowercase()
    };
    if let Err(e) = dispatch(&cmd, &args) {
        eprintln!("{e}");
        std::process::exit(if e.starts_with("Bilinmeyen") || e.contains("seçenek") {
            64
        } else if matches!(cmd.as_str(), "validate" | "list") {
            2
        } else {
            3
        });
    }
}
