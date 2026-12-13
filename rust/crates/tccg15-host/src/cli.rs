//! Command line parsing (flags are case-insensitive, last one wins).

use std::path::PathBuf;

#[derive(Clone, Debug, Default)]
pub struct Cli {
    pub simulate: bool,
    pub minimized: bool,
    pub safe_mode: bool,
    pub no_elevate: bool,
    pub perf: bool,
    pub diagnostics: bool,
    pub diagnostics_out: Option<PathBuf>,
    pub export_settings: Option<PathBuf>,
    pub import_settings: Option<PathBuf>,
    pub help: bool,
    pub elevated: bool,
    pub smoke: bool,
    pub bench_seconds: Option<u64>,
    pub perf_trace: bool,
    pub shot: Option<PathBuf>,
    pub shot_all: Option<PathBuf>,
    pub shot_page: String,
    pub shot_theme: String,
}

pub fn parse<I: Iterator<Item = String>>(args: I) -> Cli {
    let mut cli = Cli::default();
    let mut iter = args.peekable();
    while let Some(arg) = iter.next() {
        let lower = arg.to_ascii_lowercase();
        match lower.as_str() {
            "--simulate" | "--sim" => cli.simulate = true,
            "--minimized" | "-m" => cli.minimized = true,
            "--safe-mode" => cli.safe_mode = true,
            "--no-elevate" => cli.no_elevate = true,
            "--perf" => cli.perf = true,
            "--diagnostics" => cli.diagnostics = true,
            "--elevated" => cli.elevated = true,
            "--smoke" => cli.smoke = true,
            "--perf-trace" => cli.perf_trace = true,
            "--bench" => {
                if let Some(value) = iter.next() {
                    cli.bench_seconds = value.parse::<u64>().ok();
                }
            }
            "--shot" => {
                if let Some(value) = iter.next() {
                    cli.shot = Some(PathBuf::from(value));
                }
            }
            "--shot-page" => {
                if let Some(value) = iter.next() {
                    cli.shot_page = value;
                }
            }
            "--shot-all" => {
                if let Some(value) = iter.next() {
                    cli.shot_all = Some(PathBuf::from(value));
                }
            }
            "--shot-theme" => {
                if let Some(value) = iter.next() {
                    cli.shot_theme = value;
                }
            }
            "--help" | "-h" | "/?" => cli.help = true,
            "--diagnostics-out" => {
                if let Some(value) = iter.next() {
                    cli.diagnostics_out = Some(PathBuf::from(value));
                }
            }
            "--export-settings" => {
                if let Some(value) = iter.next() {
                    cli.export_settings = Some(PathBuf::from(value));
                }
            }
            "--import-settings" => {
                if let Some(value) = iter.next() {
                    cli.import_settings = Some(PathBuf::from(value));
                }
            }
            _ => {}
        }
    }
    if cli.shot_page.is_empty() {
        cli.shot_page = "overview".to_string();
    }
    if cli.shot_theme.is_empty() {
        cli.shot_theme = "dark".to_string();
    }
    cli
}

pub fn help_text() -> String {
    format!(
        "TCC-G15 Modern {} (Rust)\n\n\
用法:TccG15.exe [选项]\n\n\
  --minimized, -m          启动后直接驻留托盘\n\
  --simulate, --sim        模拟后端(无需 Dell 硬件)\n\
  --safe-mode              只读:不切模式、不写风扇\n\
  --no-elevate             不允许自动提权\n\
  --perf                   每 10 秒记录性能数据到日志\n\
  --shot <路径>            离屏渲染一张界面截图(PNG)后退出\n\
  --shot-page <页面>       overview / curve / history / settings / diagnostics\n\
  --shot-theme <主题>      dark / light\n\
  --shot-all <目录>        渲染全部页面(深浅各一套)后退出\n\
  --bench <秒>             运行指定秒数后退出并记录内存/CPU(配 --perf)\n\
  --diagnostics            生成只读硬件自检报告(Markdown)\n\
  --diagnostics-out <路径> 指定报告文件或目录\n\
  --export-settings <路径> 导出配置后退出\n\
  --import-settings <路径> 导入配置后启动\n\
  --help, -h               显示本帮助\n\n\
运行需要管理员权限才能写风扇/模式;未提权时自动降级为只读。\n",
        env!("CARGO_PKG_VERSION")
    )
}
