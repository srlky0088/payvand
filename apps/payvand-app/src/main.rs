//! Payvand application binary.
//!
//! With the `gui` feature this runs the native Slint UI (compiled from
//! `ui/*.slint`, never a `WebView`). Without it, it is the headless core
//! reporter proving the composition root links and resolving platform
//! services — the honest Phase 0 state when crates.io is unavailable.

use std::process::ExitCode;

fn main() -> ExitCode {
    #[cfg(feature = "gui")]
    {
        match payvand_app::run_gui() {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("خطا در اجرای رابط گرافیکی: {err}");
                ExitCode::from(2)
            }
        }
    }
    #[cfg(not(feature = "gui"))]
    {
        let args: Vec<String> = std::env::args().collect();
        if args.iter().any(|arg| arg == "--help" || arg == "-h") {
            println!("payvand-app — پیوند (هسته فاز صفر)");
            println!();
            println!(
                "GUI (Slint) در گیت CI فاز صفر فعال می‌شود؛ این باینری هسته را اجرا و وضعیت قابلیت‌ها را گزارش می‌کند."
            );
            return ExitCode::SUCCESS;
        }
        println!("{}", payvand_app::headless_report());
        ExitCode::SUCCESS
    }
}
