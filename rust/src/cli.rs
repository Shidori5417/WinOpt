mod actions;
mod apps;
mod catalog;
mod debloat;
mod engine;
mod frames;
mod games;
mod network;
mod path;
mod profiles;
mod sensors;
mod startup;
mod storage;
mod system;

const HELP: &str = r#"WinOpt • Windows x64

  winopt list | validate | audit [--catalog ad,...] [--only id,...] [--details]
  winopt apply [--catalog ad,...] [--only id,...] [--dry-run] [--yes]
               [--no-restore-point] [--restart-explorer]
  winopt journals | revert [--journal dosya] [--yes] [--restart-explorer]
  winopt hardware | measure | monitor | health | drivers | traffic | battery
  winopt startup | services [--only ad,...] [--details]
  winopt startup --enable AD | --disable AD [--dry-run] [--yes]
  winopt services --manual AD | --auto AD | --disable AD [--dry-run] [--yes]
  winopt storage [--details] [--browsers] | --history | --large dizin | --duplicates dizin
  winopt debloat [--only ad,...] | --profiles | --profile ad | --history
  winopt debloat --profile ad --remove --dry-run | --yes
  winopt storage --clean --dry-run | --yes
  winopt bench [--rounds 1-10] [--no-ping] [--save] | --history | --quality
  winopt apps help
  winopt frames dosya.csv | --history
  winopt games [--gpu DOSYA 0|1|2 --dry-run | --yes]
  winopt profiles list | recommend | preview AD | apply AD --yes
  winopt profiles export DOSYA [AD] | preview-import DOSYA | import DOSYA --yes
  winopt profiles backup [DOSYA] | backups | diff DOSYA | restore DOSYA --yes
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
        "apps" => apps::run(args),
        "debloat" => debloat::run(args),
        "storage" => storage::run(args),
        "bench" => network::run(args),
        "frames" => frames::run(args),
        "games" => games::run(args),
        "profiles" => profiles::run(args),
        "path" => path::run(args),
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
