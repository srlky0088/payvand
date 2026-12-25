//! Payvand application composition root.
//!
//! Phase 0 status: the Slint GUI (`ui/*.slint`, compiled natively with
//! the Rust API — never a `WebView`) is gated on the CI target build
//! matrix because crates.io is unreachable from the offline development
//! sandbox. This binary is the headless core entry point: it proves the
//! composition root links, resolves platform services, and reports the
//! honest Phase 0 capability state instead of showing a fake UI.

use payvand_platform::{Clock as _, SystemClock};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("payvand-app — پیوند (هسته فاز صفر)");
        println!();
        println!(
            "GUI (Slint) در گیت CI فاز صفر فعال می‌شود؛ این باینری هسته را اجرا و وضعیت قابلیت‌ها را گزارش می‌کند."
        );
        return;
    }

    let now = SystemClock.now_unix();
    println!("پیوند — Payvand {}", env!("CARGO_PKG_VERSION"));
    println!("وضعیت: هسته دامنه/کاربرد آماده؛ رابط Slint و موتور PAdES در انتظار گیت CI فاز صفر.");
    println!(
        "زمان سیستم (Unix): {}",
        payvand_localization::format_int_fa(now)
    );
    println!(
        "اسناد نمونه: {}",
        payvand_domain::DocumentKind::Agreement.key()
    );
}
