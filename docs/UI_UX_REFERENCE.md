# Payvand — UI/UX Reference and Native Implementation Guide

## 1. Source of visual reference

The user-provided archive `zed-pay-main.zip` contains the ZED Pay application source and four screenshots. The reference screenshots copied into this repository are:

- `ui-reference/zedpay-home-desktop.png`
- `ui-reference/zedpay-admin-desktop.png`
- `ui-reference/zedpay-project-and-form-desktop.png`
- `ui-reference/zedpay-mobile.png`

Use them as visual references for layout, rhythm, color, typography, and interaction patterns only. Do not copy the website implementation, React components, HTML, CSS, JavaScript, payment/donation domain, backend, or API design.

Payvand must be implemented in compiled native Rust/Slint. No WebView and no web frontend.

## 2. Visual identity

The reference uses a very dark, restrained, high-contrast palette. These values are taken from the uploaded source theme (`apps/web/src/site/theme.ts` and `apps/web/src/styles/index.css`).

### Dark palette

| Token | Hex | Usage |
|---|---|---|
| `bg` | `#060807` | App background |
| `panel` | `#0A0D0B` | Main shell/panel |
| `surface` | `#101411` | Cards/surfaces |
| `raised` | `#181D19` | Hover/raised controls |
| `line` | `#232B26` | Hairline borders/dividers |
| `ink` | `#EEF4F0` | Primary text |
| `muted` | `#8D9A92` | Secondary text |
| `accent` | `#24EA87` | Primary action, active item, emphasis |
| `accent-strong` | `#4BF29F` | Hover/pressed accent |
| `on-accent` | `#032313` | Text on accent buttons |
| `danger` | `#FF6B6B` | Errors/destructive state |
| `warn` | `#F5C451` | Warning/pending state |

### Light palette

| Token | Hex | Usage |
|---|---|---|
| `bg` | `#E6EBE7` | App background |
| `panel` | `#F3F6F4` | Main shell/panel |
| `surface` | `#FFFFFF` | Cards/surfaces |
| `raised` | `#EDF1EE` | Hover/raised controls |
| `line` | `#DBE2DD` | Borders/dividers |
| `ink` | `#101713` | Primary text |
| `muted` | `#5C6A62` | Secondary text |
| `accent` | `#24EA87` | Main accent |
| `accent-ink` | `#067A43` | Accent text on light surface |
| `danger` | `#C62F3B` | Errors |
| `warn` | `#8A6100` | Warnings |

All colors belong in one design-token module. No scattered hard-coded colors in screen code.

## 3. Typography and RTL

- Primary font: Vazirmatn Variable.
- Prefer a locally bundled, subsetted font for Persian, Arabic glyphs used by Persian text, Latin, digits, punctuation, and common symbols.
- Keep fallback fonts per OS in case the font asset is missing.
- RTL must be the default layout direction, not a late mirroring pass.
- Mixed-direction values (fingerprints, UUIDs, hashes, paths, email addresses, URLs, algorithm names) must be isolated as LTR runs.
- Persian form labels, validation, empty states, buttons, status text, and accessibility labels must be written in Persian.
- Test Persian joining, ZWNJ, Arabic/Persian Yeh and Kaf normalization policy, punctuation, numerals, and text selection.
- Do not normalize the signed document content silently. Any Unicode normalization policy applies only to optional search/index metadata and must preserve original bytes/content for signature.

## 4. Shape and spacing

Reference traits:
- Compact, functional screen density.
- Thin, low-contrast borders.
- Cards around 12–16 px radius; dialog/bottom sheet around 20–24 px.
- Inputs use dark inset surfaces and subtle borders.
- Primary buttons are emerald with dark text.
- Status labels are compact pills; green for successful, amber for pending/attention, red for failed/destructive.
- Shadows are subtle and mostly used for floating controls; avoid large glow.
- No large gradients, excessive glassmorphism, oversized cards, or ornamental empty space.
- Keep consistent 4/8/12/16/24/32 dp spacing scale.

Motion:
- Short, subtle transitions only where they communicate state.
- Respect OS reduce-motion accessibility settings.
- No looping idle animations, pulsing background, animated charts running continuously, or frame polling.

## 5. Desktop shell

Use the admin screenshot as the main reference:
- Right-side vertical navigation rail/sidebar (RTL), approximately 14–16 rem at typical desktop width.
- Brand mark and "پیوند" at top.
- Navigation items compact, icon + Persian label.
- Active navigation item uses a raised subtle surface and a thin emerald marker.
- Main work surface sits in a bordered rounded shell.
- Top bar contains quick search/command palette (`Ctrl+K` on desktop), optional notifications, and theme toggle.
- Main content aligns to a consistent maximum width and uses compact cards, tables, and charts only when useful.
- Use native window title bar/system menus where they fit the target OS; never emulate an entire web browser chrome.

Suggested Payvand navigation:
1. نمای کلی
2. اسناد
3. سند جدید
4. امضاها
5. بررسی اصالت
6. هویت‌های من
7. مخاطبان مورد اعتماد
8. گزارش‌ها / رخدادها
9. تنظیمات

Hide or disable entries for features not implemented. No fake statistics or decorative dashboard data.

## 6. Mobile shell

Use `zedpay-mobile.png` for density and responsive rhythm and `zedpay-admin-desktop.png` for navigation semantics:
- Top row with brand/title and back navigation.
- Content stacked vertically with comfortable touch targets.
- Bottom floating rounded navigation bar with up to four primary destinations.
- A "بیشتر" action opens a native bottom sheet with secondary destinations.
- Respect iOS/Android safe areas and keyboard insets.
- Sheets should become bottom-anchored on mobile and centered dialogs on desktop.
- No tiny table horizontally overflowing; convert rows to stacked information cards.

## 7. Payvand screen mapping

Do not reproduce ZED Pay's donation/payment screens as-is. Re-map its visual patterns to Payvand.

| Reference pattern | Payvand screen |
|---|---|
| Overview dashboard with compact figures | تعداد اسناد، نیازمند امضا، امضاشده، نیازمند بررسی |
| Project list/table | فهرست اسناد با نوع، تاریخ، مشارکت‌کنندگان، وضعیت |
| Project detail + form on desktop | جزئیات سند + فرم ایجاد/امضا |
| Donation amount segmented control | نوع سند یا روش گردش امضا (not amount) |
| Donor name/message form | مشخصات طرفین، موضوع، توضیح، متن سند |
| Payment status pill | وضعیت سند و وضعیت مستقل هر امضا |
| Search button / Ctrl+K | جستجوی اسناد، هویت‌ها، فرمان‌ها |
| Mobile bottom nav | نمای کلی، اسناد، سند جدید، بیشتر |
| Empty state bit pattern | خالی بودن اسناد/هویت‌ها/نتایج جستجو |
| Alerts/notifications | امضای در انتظار، بررسی ناقص، گواهی نیازمند توجه |

Financial fields must not appear unless user explicitly selects an optional financial section.

## 8. Required native components

Implement reusable Slint components:
- `AppShell`
- `DesktopSidebar`
- `MobileBottomNavigation`
- `TopBar`
- `PageHeader`
- `Card`
- `PrimaryButton`, `SecondaryButton`, `IconButton`
- `TextField`, `MultilineField`, `SelectField`
- `SegmentedControl`
- `StatusPill`
- `DataRow` / `DocumentListItem`
- `Dialog` and mobile `BottomSheet`
- `Toast`
- `EmptyState`
- `LoadingSkeleton`
- `SearchPalette`
- `DocumentPreviewPane`
- `SignatureList`
- `VerificationResultRow`

Shared components must implement keyboard focus, touch behavior, disabled state, errors, accessibility names, and RTL geometry.

## 9. Key screens

1. First-run welcome and local privacy explanation.
2. Identity creation/import and P12 unlock.
3. Dashboard.
4. Document list with type/status filters and search.
5. New document wizard/editor.
6. PDF preview and final pre-sign review.
7. Select identity and enter P12 password.
8. Signer/participant management.
9. Multi-signature progress.
10. Verification report.
11. Trusted contacts / QR fingerprint exchange.
12. Settings: language, theme, data directory, optional network checks, privacy.

## 10. UI quality gates

- Match the supplied screenshots at desktop 1280×900 and mobile 390×844 in visual tests.
- Verify RTL geometry and Persian glyph rendering on all targets.
- Verify keyboard navigation and focus outline.
- Verify touch target size and safe areas on mobile.
- Verify light/dark theme contrast.
- Verify accessibility labels for all actionable controls.
- Verify reduced-motion behavior.
- Do not use emoji as UI icons; use a small bundled vector icon set.
