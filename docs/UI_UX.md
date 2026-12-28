# Payvand — UI/UX specification from supplied ZED Pay reference

## 1. Source
The user uploaded zed-pay-main.zip. Its source theme and four screenshots are the visual source of truth:
- desktop home: 1280×900
- admin dashboard: 1280×900
- project/detail and form: 1280×900
- mobile screen: 390×844

Copy only visual language and interaction patterns. Do not copy ZED Pay's payment/donation model or React/HTML/CSS/JavaScript code. Payvand is Rust + compiled Slint, no WebView.

## 2. Extracted visual tokens

Dark:
- background #060807
- panel #0A0D0B
- surface #101411
- raised #181D19
- border/line #232B26
- primary text #EEF4F0
- muted text #8D9A92
- accent #24EA87
- accent hover #4BF29F
- text on accent #032313
- error #FF6B6B
- warning #F5C451

Light:
- background #E6EBE7
- panel #F3F6F4
- surface #FFFFFF
- raised #EDF1EE
- line #DBE2DD
- text #101713
- muted #5C6A62
- accent #24EA87
- accent text #067A43
- error #C62F3B
- warning #8A6100

Font: Vazirmatn Variable. All tokens in one theme module; no scattered hard-coded colors.

## 3. Visual character
Very dark minimal canvas, restrained green accent, dark charcoal layers. Thin subtle borders; compact cards; low elevation; no neon glow, large gradients, heavy glassmorphism, oversized cards, or ornamental empty space. Inputs use dark inset surfaces and compact Persian labels/hints/errors. Primary CTA is emerald with dark foreground. Status pill green/amber/red. Short subtle transitions; respect reduced motion. No continuously animated controls or polling.

## 4. Desktop layout
At 1280×900 match source admin screenshot:
- right-side vertical navigation rail/sidebar RTL, approx 14–16rem;
- brand at top;
- active navigation uses raised dark surface and slim emerald marker;
- main content in dark panel/surface with fine outline and rounded shell;
- top bar with quick search/command palette (Ctrl+K), theme toggle, context actions;
- compact real-data cards, subtle table dividers, hover state;
- native window title bar/system menus where appropriate.

Payvand navigation:
1. نمای کلی
2. اسناد
3. سند جدید
4. امضاها
5. بررسی اصالت
6. هویت‌های من
7. مخاطبان مورد اعتماد
8. تنظیمات

## 5. Mobile layout
At 390×844 follow source density:
- compact top header/back navigation;
- single-column stacked content;
- floating rounded bottom navigation with up to 4 primary actions;
- "بیشتر" opens a bottom sheet;
- respect Android/iOS safe areas, keyboard, gesture areas;
- no wide overflowing tables; rows become stacked cards;
- comfortable touch targets.

Implementation note (1.0.3 responsive overhaul): a single Slint
layout tree serves every platform and screen size. Windows below
720px wide get the mobile chrome: top bar padded clear of the
Android status bar, bottom bar lifted clear of the gesture area,
2×2 overview metrics, stacked quick actions. Wider windows get
the §4 rail, a 4-up metric row, and side-by-side quick actions.
Page content is capped at a 760px measure and centered; cards,
rows and buttons request natural heights (`vertical-stretch: 0`)
so nothing stretches into tall empty panels at any window size.
Verified by the Android emulator smoke screenshot and a Linux
Xvfb screenshot job in CI (`android-smoke-evidence`,
`linux-ui-screenshots` artifacts).

## 6. Map reference patterns to Payvand
- overview metrics → document count, waiting signatures, completed signatures, verification warnings;
- project table → document list with kind, title, date, parties, state;
- detail/form layout → document detail/participant form;
- segmented selector → document kind or signature flow, never a mandatory amount;
- name/message form → parties, subject, notes, document text;
- payment status pill → document state and independent signer states;
- quick search → documents/identities/commands;
- mobile nav → Overview / Documents / New Document / More.
No money/amount/currency UI unless user explicitly adds optional financial terms.

## 7. Reusable native components
Implement in Slint:
AppShell, DesktopSidebar, MobileBottomNav, TopBar, PageHeader, Card, PrimaryButton, SecondaryButton, IconButton, TextField, MultilineField, SelectField, SegmentedControl, StatusPill, DocumentListItem, DataRow, Dialog, BottomSheet, Toast, EmptyState, LoadingSkeleton, SearchPalette, PDFPreviewPane, SignatureList, VerificationResultRow.

Every control needs accessible labels, focus, disabled/error state, keyboard and touch behavior, RTL geometry.

## 8. Screens
First run/privacy; create/import identity; P12 unlock; dashboard; document list/search/filter; new document wizard/editor; PDF preview/pre-sign confirmation; choose identity and unlock; participant/signature workflow; verification report; trusted contact fingerprint/QR exchange; evidence export; settings.

## 9. Design QA
Compare at 1280×900 and 390×844. Test RTL and Persian shaping on every target, mixed LTR values, text selection, input cursor, keyboard focus, shortcuts, screen reader labels, touch targets, safe areas, light/dark contrast, and reduced motion.
