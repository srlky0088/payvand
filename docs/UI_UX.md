# Payvand — Native UI/UX Design System

This is a platform-adaptive design guide, not a requirement to make Android, Windows and GTK controls pixel-identical. Native controls and platform conventions take priority when they improve accessibility and usability.

## 1. Visual source and product mapping

The supplied ZED Pay archive is a visual reference only. Reuse its compact layout rhythm, restrained dark surfaces, thin borders, Persian-first hierarchy and emerald accent. Do not copy its React/HTML/CSS/JavaScript implementation, logo/artwork, payment/donation model or backend.

Payvand is a general electronic-document product. Financial fields are optional and must not dominate the navigation or dashboard.

## 2. Design tokens

Dark theme:

| Token | Value | Use |
|---|---|---|
| background | #060807 | Application background |
| panel | #0A0D0B | Main work surface |
| surface | #101411 | Cards and input surfaces |
| raised | #181D19 | Hover/selected surfaces |
| line | #232B26 | Borders and dividers |
| text | #EEF4F0 | Primary text |
| muted | #8D9A92 | Secondary text |
| accent | #24EA87 | Primary action and active marker |
| accent-hover | #4BF29F | Hover/pressed accent |
| on-accent | #032313 | Text on accent |
| danger | #FF6B6B | Error/destructive |
| warning | #F5C451 | Attention/pending |

Light theme:

| Token | Value | Use |
|---|---|---|
| background | #E6EBE7 | Application background |
| panel | #F3F6F4 | Main work surface |
| surface | #FFFFFF | Cards and inputs |
| raised | #EDF1EE | Hover/selected surface |
| line | #DBE2DD | Borders and dividers |
| text | #101713 | Primary text |
| muted | #5C6A62 | Secondary text |
| accent | #24EA87 | Primary action |
| accent-text | #067A43 | Accent text on light surface |
| danger | #C62F3B | Error/destructive |
| warning | #8A6100 | Attention/pending |

Do not scatter raw color values across screen code. Use one token source per front end with the same token names and values. Native system controls may retain OS-native appearance when recoloring them would harm accessibility or platform convention.

## 3. Typography and bidirectional text

- Primary Persian font: Vazirmatn Variable from the existing licensed asset, subject to font licensing checks. Do not add another copy if the asset is already available.
- Use operating-system fallback fonts if the bundled font is unavailable.
- The overall page/navigation direction is RTL by default.
- Text alignment alone is not RTL. Set actual layout direction and test order of controls, icons, menus and focus.
- Hashes, UUIDs, certificate fingerprints, paths, URLs, email addresses, algorithm names and other machine values are LTR-isolated.
- Test Persian Yeh/Kaf, Arabic glyph forms, ZWNJ, punctuation, Persian and Latin digits, mixed-script paragraphs, selection and caret movement.
- Do not silently normalize signed source text. Any normalization policy is restricted to search/index metadata and must preserve original signed content.

## 4. Density, spacing and shape

- Prefer compact, task-oriented surfaces.
- Use a 4/8/12/16/24/32 dp/px spacing rhythm, adjusted to each platform's scale system.
- Card radius: around 12–16 logical units; modal/sheet radius: around 20–24 where native convention permits.
- Thin borders, restrained shadows and clear state colors.
- No giant decorative cards, empty vertical stretching, neon glow, large gradients or heavy glassmorphism.
- Buttons and form controls must use comfortable platform-appropriate hit targets.
- Avoid unnecessary animation; respect reduced-motion settings.

## 5. Desktop shell (GTK and Win32)

At 1280×900:
- RTL navigation rail on the right, approximately 14–16 rem where window width allows.
- Brand/title at the top.
- Navigation row uses a subtle selected surface and a thin emerald active marker.
- Main work area has a clear hierarchy and sensible maximum content width.
- Compact top toolbar with search/command access (Ctrl+K on desktop), theme setting and context actions.
- Metrics use four columns only when enough width exists.
- Lists/tables use compact rows and subtle dividers; provide a useful narrow-window alternative.
- Use native title bar, system menus and file dialogs.

Suggested destinations:
1. نمای کلی
2. اسناد
3. سند جدید
4. امضاها
5. بررسی اصالت
6. هویت‌های من
7. مخاطبان مورد اعتماد
8. تنظیمات

Hide destinations that are not implemented. No fake statistics, placeholder charts or inert navigation items.

## 6. Android shell

Android is a phone-first native interface:
- Use system status/navigation bars and Android back navigation.
- Compact top app bar with title/back action.
- One-column scrolling content at phone widths.
- Up to four primary bottom-navigation destinations; a native bottom sheet/dialog holds secondary destinations.
- Respect WindowInsets for status bar, navigation bar, display cutout and IME keyboard.
- Keep primary touch actions reachable; do not place a primary button behind the system navigation area.
- On narrow screens, transform table rows into stacked information cards. Never force horizontal scrolling for ordinary document metadata.
- Do not show the desktop sidebar on a phone.
- Avoid large cards that consume the whole viewport when their content is only one label and one number.

## 7. Screen mapping

| Pattern | Payvand screen |
|---|---|
| Overview metrics | Documents, signatures awaiting action, completed signatures, verification attention |
| Project list | Documents: kind, title, date, parties and state |
| Project detail/form | Document detail, parties and signing workflow |
| Segmented selector | Document type or signature flow (not a required amount) |
| Name/message form | Parties, subject, notes and document content |
| Status badge | Document state and independent signer/verification states |
| Quick search | Documents, identities and commands |
| Mobile bottom nav | Overview, Documents, New Document, More |
| Empty state | No documents, no identities, no pending signatures |

Verification must never be expressed as a single reassuring green state if important trust dimensions are unknown.

## 8. Required screens and states

1. First-run welcome and local privacy explanation.
2. Identity create/import, fingerprint and public QR.
3. P12 unlock prompt.
4. Overview dashboard with actual local data or a truthful empty state.
5. Document list/search/filter.
6. New document wizard/editor.
7. PDF preview and final pre-sign review.
8. Select identity and confirm exact revision/hash.
9. Multi-signer progress.
10. Verification report with each dimension separate.
11. Trusted contacts and fingerprint comparison.
12. Evidence export.
13. Settings: language, theme, local data location and optional network checks.

Every screen must define loading, empty, success, error, disabled and confirmation states. Do not add a button until its action exists.

## 9. Responsive QA sizes

Desktop: 1280×900, 1366×768, 1920×1080 at 125/150% scale, and a narrow 800×650 window.

Android: 360×800, 390×844 and 432×960 logical viewport; Persian and English device locales; keyboard open; dialogs open; gesture navigation and three-button navigation.

Screenshots must be captured from the running native application and visually inspected. A clean compile, OCR output or a nonblank image does not establish layout correctness.
