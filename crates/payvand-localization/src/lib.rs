//! Persian (Farsi) UI strings and text helpers.
//!
//! Persian-first per `docs/SPEC.md` section 9. Technical values (hashes, UUIDs,
//! paths, fingerprints) are LTR-isolated with Unicode bidi controls so
//! mixed-direction UI text cannot reorder them (SPEC section 9).

use payvand_domain::{
    ChainStatus, CmsStatus, DocumentKind, DocumentStatus, IntegrityStatus, OverallStatus,
    ParticipantRole, RevisionStatus, RevocationStatus, TimestampStatus, TrustLevel,
};

/// Zero-width non-justifier used inside Persian words such as
/// «می‌خواهم» / «نیم‌فاصله». Layout code must never split words at ZWNJ.
pub const ZWNJ: char = '\u{200c}';

const PERSIAN_DIGITS: [char; 10] = ['۰', '۱', '۲', '۳', '۴', '۵', '۶', '۷', '۸', '۹'];

#[must_use]
pub fn kind_label(kind: &DocumentKind) -> String {
    match kind {
        DocumentKind::Agreement => "قرارداد".to_owned(),
        DocumentKind::Commitment => "تعهدنامه".to_owned(),
        DocumentKind::Request => "درخواست".to_owned(),
        DocumentKind::Consent => "رضایت‌نامه".to_owned(),
        DocumentKind::Declaration => "اظهارنامه".to_owned(),
        DocumentKind::Notice => "اخطاریه / اعلام".to_owned(),
        DocumentKind::Minutes => "صورت‌جلسه".to_owned(),
        DocumentKind::Custom(name) => name.clone(),
    }
}

#[must_use]
pub fn role_label(role: &ParticipantRole) -> String {
    match role {
        ParticipantRole::Author => "نویسنده".to_owned(),
        ParticipantRole::Signer => "امضاکننده".to_owned(),
        ParticipantRole::Witness => "شاهد".to_owned(),
        ParticipantRole::Recipient => "گیرنده".to_owned(),
        ParticipantRole::Custom(name) => name.clone(),
    }
}

/// Persian label for a document workflow status.
#[must_use]
pub fn status_label(status: DocumentStatus) -> &'static str {
    match status {
        DocumentStatus::Draft => "پیش‌نویس",
        DocumentStatus::ReadyForSignature => "آمادهٔ امضا",
        DocumentStatus::PartiallySigned => "امضاشدهٔ جزئی",
        DocumentStatus::FullySigned => "امضاشدهٔ کامل",
        DocumentStatus::Rejected => "ردشده",
        DocumentStatus::Superseded => "منسوخ‌شده",
        DocumentStatus::Archived => "بایگانی‌شده",
    }
}

#[must_use]
pub fn trust_label(trust: TrustLevel) -> &'static str {
    match trust {
        TrustLevel::SelfAsserted => "خوداظهاری (بدون اثبات هویت مدنی)",
        TrustLevel::FingerprintMatched => "اثر انگشت گواهی از کانال مستقل تطبیق داده شد",
        TrustLevel::CaValidated => "توسط مرجع صدور معتبر تأیید شد",
    }
}

#[must_use]
pub fn integrity_label(status: IntegrityStatus) -> &'static str {
    match status {
        IntegrityStatus::Valid => "معتبر",
        IntegrityStatus::Invalid => "نامعتبر",
        IntegrityStatus::Unknown => "نامشخص",
    }
}

#[must_use]
pub fn cms_label(status: CmsStatus) -> &'static str {
    match status {
        CmsStatus::Valid => "معتبر",
        CmsStatus::Invalid => "نامعتبر",
        CmsStatus::Unknown => "نامشخص",
    }
}

#[must_use]
pub fn chain_label(status: ChainStatus) -> &'static str {
    match status {
        ChainStatus::Valid => "معتبر",
        ChainStatus::Invalid => "نامعتبر",
        ChainStatus::Expired => "منقضی شده",
        ChainStatus::NotYetValid => "هنوز معتبر نشده",
        ChainStatus::Unknown => "نامشخص",
        ChainStatus::Unavailable => "در دسترس نیست",
    }
}

#[must_use]
pub fn revocation_label(status: RevocationStatus) -> &'static str {
    match status {
        RevocationStatus::Good => "ابطال نشده",
        RevocationStatus::Revoked => "ابطال شده",
        RevocationStatus::Unknown => "نامشخص",
        RevocationStatus::Unavailable => "در دسترس نیست",
        RevocationStatus::NotChecked => "بررسی نشده",
    }
}

#[must_use]
pub fn timestamp_label(status: TimestampStatus) -> &'static str {
    match status {
        TimestampStatus::Valid => "معتبر",
        TimestampStatus::Invalid => "نامعتبر",
        TimestampStatus::NotPresent => "وجود ندارد",
        TimestampStatus::Unavailable => "در دسترس نیست",
    }
}

#[must_use]
pub fn revision_label(status: RevisionStatus) -> &'static str {
    match status {
        RevisionStatus::NoLaterRevisions => "بدون ویرایش بعدی",
        RevisionStatus::LaterRevisionsPermitted => "ویرایش‌های بعدی مجاز",
        RevisionStatus::LaterRevisionsDisallowed => "ویرایش بعدی غیرمجاز",
        RevisionStatus::Unknown => "نامشخص",
    }
}

#[must_use]
pub fn overall_label(status: OverallStatus) -> &'static str {
    match status {
        OverallStatus::Verified => "همه بررسی‌های لازم انجام و معتبر است",
        OverallStatus::Failed => "نامعتبر",
        OverallStatus::Incomplete => "بررسی کامل انجام نشده است",
    }
}

/// Convert ASCII digits to Persian digits, preserving all other chars
/// (including ZWNJ).
#[must_use]
pub fn to_persian_digits(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '0'..='9' => PERSIAN_DIGITS[(ch as usize) - ('0' as usize)],
            other => other,
        })
        .collect()
}

/// Convert an integer to Persian digits with thousands separators (٫-like
/// grouping with the Arabic thousands separator «٬»).
#[must_use]
pub fn format_int_fa(value: i64) -> String {
    let negative = value < 0;
    let digits = value.unsigned_abs().to_string();
    let mut grouped = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push('٬');
        }
        grouped.push(ch);
    }
    let persian = to_persian_digits(&grouped);
    if negative {
        format!("-{persian}")
    } else {
        persian
    }
}

/// Wrap an LTR technical value (hash, UUID, path, URL) in first-strong
/// isolate controls so surrounding RTL text cannot visually reorder it.
#[must_use]
pub fn isolate_ltr(text: &str) -> String {
    format!("\u{2066}{text}\u{2069}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persian_digits_and_grouping() {
        assert_eq!(to_persian_digits("1404/09/30"), "۱۴۰۴/۰۹/۳۰");
        assert_eq!(format_int_fa(2_500_000), "۲٬۵۰۰٬۰۰۰");
        assert_eq!(format_int_fa(-42), "-۴۲");
        assert_eq!(format_int_fa(0), "۰");
    }

    #[test]
    fn zwnj_is_preserved_in_labels_and_digits() {
        let label = kind_label(&DocumentKind::Consent);
        assert!(label.contains(ZWNJ));
        assert!(to_persian_digits("نیم‌فاصله").contains(ZWNJ));
    }

    #[test]
    fn ltr_isolation_wraps_value() {
        let isolated = isolate_ltr("AB:CD");
        assert!(isolated.starts_with('\u{2066}'));
        assert!(isolated.ends_with('\u{2069}'));
        assert!(isolated.contains("AB:CD"));
    }

    #[test]
    fn all_kind_keys_have_persian_labels() {
        let kinds = [
            DocumentKind::Agreement,
            DocumentKind::Commitment,
            DocumentKind::Request,
            DocumentKind::Consent,
            DocumentKind::Declaration,
            DocumentKind::Notice,
            DocumentKind::Minutes,
            DocumentKind::Custom("سند ویژه".to_owned()),
        ];
        for kind in &kinds {
            assert!(
                !kind_label(kind).is_empty(),
                "missing label for {:?}",
                kind.key()
            );
        }
    }

    #[test]
    fn all_statuses_have_persian_labels() {
        for status in [
            DocumentStatus::Draft,
            DocumentStatus::ReadyForSignature,
            DocumentStatus::PartiallySigned,
            DocumentStatus::FullySigned,
            DocumentStatus::Rejected,
            DocumentStatus::Superseded,
            DocumentStatus::Archived,
        ] {
            assert_ne!(status_label(status), "", "missing label");
            assert!(!status_label(status).contains('\u{fffd}'));
        }
        assert_eq!(status_label(DocumentStatus::FullySigned), "امضاشدهٔ کامل");
    }
}
