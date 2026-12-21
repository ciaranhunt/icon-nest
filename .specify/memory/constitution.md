<!--
Sync Impact Report
- Version change: (template) → 1.0.0
- Modified principles: N/A (initial adoption)
- Added sections: Core Principles, Additional Constraints, Development Workflow, Governance
- Removed sections: N/A
- Follow-up TODOs: None
-->

# Icon Nest Constitution

## Core Principles

### I. 真实桌面优先，不移动用户文件

Icon Nest MUST organize desktop items by changing presentation and grouping only.
It MUST NOT move, rename, or copy user files as part of creating, editing, or
removing a fence. Desktop items MUST continue to resolve to their real locations
(filesystem paths or Windows Shell virtual items). User-initiated drag-and-drop
to Windows Explorer MUST follow normal Shell semantics, but the application
itself MUST NOT relocate desktop files into an application-managed folder.
Rationale: desktop organization must never risk data loss or break shortcuts,
cloud sync, or other applications that rely on real paths.

### II. 接管图标层必须可恢复

When Icon Nest hides the native desktop icon layer to render fences, it MUST
preserve the user's ability to access desktop icons at all times. Normal exit,
crash, forced termination, Explorer restart, and update MUST restore or
re-establish the native desktop icon view. The application MUST provide an
explicit recovery path (tray action and command-line flag) that restores native
desktop icons without starting the full UI. It MUST NOT change the user's
Windows "Show desktop icons" preference. Rationale: a desktop organizer that can
leave the desktop empty is unacceptable.

### III. 用户空间与最小权限

Icon Nest MUST run as a standard user and MUST NOT require administrator
privileges. It MUST NOT install kernel drivers, shell extensions, or
system-wide services in the first release. All persistent data MUST be stored
in the current user's profile. The application MUST acquire only the minimum
Windows Shell and input permissions needed for desktop organization. Rationale:
least privilege reduces security risk and avoids UIPI drag-and-drop failures
with Explorer.

### IV. 原生 Shell 行为一致

Desktop items MUST preserve their Windows Shell identity and behavior: opening,
renaming, deleting to the Recycle Bin, drag-and-drop with Explorer, and icon
presentation MUST use supported Shell APIs or documented Win32 behavior.
Virtual items such as Recycle Bin, This PC, and Network MUST be represented as
Shell items, not faked as filesystem paths. Unsupported Shell interactions MUST
be visibly disabled rather than silently failing or corrupting state. Rationale:
users expect desktop icons to behave like Windows desktop icons.

### V. 可验证的 Rust + GPUI 边界

The first release MUST use Rust and GPUI for the desktop UI, with
Windows-specific integration isolated behind a platform boundary. Domain rules
(fence layout, item assignment, sorting, persistence, state transitions) MUST be
testable without a live Windows desktop or GPUI window. Platform-specific
behavior MUST be verified with focused Windows integration tests or documented
manual checks. New crates or Windows APIs MUST be justified by a concrete
requirement and pinned to a verified version. Rationale: GPUI and Win32 are
fast-moving; a clean boundary keeps core logic testable and limits platform
risk.

### VI. 布局持久化与故障安全

Fence definitions, item assignments, icon order, and appearance settings MUST
be persisted atomically with a schema version and backup. Corrupt or unreadable
configuration MUST fall back to a safe state without deleting user data, and the
application MUST report the recovery to the user. Multi-monitor and DPI changes
MUST preserve fence bounds within the visible work area. Rationale: desktop
layouts are valuable user configuration and must survive crashes, updates, and
hardware changes.

## Additional Constraints

- Target platform: Windows 10 22H2 and Windows 11 on x64; macOS, Linux, and
  ARM64 are out of scope for the first release.
- UI stack: Rust + GPUI. Windows Shell and Win32 integration MUST be isolated in
  a Windows-only crate; the pure domain crate MUST build and test on non-Windows
  hosts.
- The first release MUST NOT move desktop files into an application-managed
  folder, MUST NOT require administrator rights, and MUST NOT install a kernel
  driver or shell extension.
- The application MUST run as a single instance per user session and MUST
  support starting with Windows as an opt-in setting.
- Visual effects such as acrylic or blur MUST remain optional and MUST NOT block
  core desktop icon organization when unavailable.
- User-facing text MUST default to Simplified Chinese, with strings structured
  for future localization.
- Third-party trademarks MUST NOT be used as the product name, icon, or
  branding.

## Development Workflow

- Every feature MUST map to an explicit user story in `specs/` and MUST preserve
  the principles above. Any exception requires a documented rationale and owner
  approval before implementation.
- A technical spike MUST validate desktop-layer window placement, native desktop
  icon takeover and recovery, Shell item enumeration, and OLE drag-and-drop
  before the corresponding P1 implementation is considered ready.
- Changes to desktop icon takeover, Shell operations, persistence, or recovery
  MUST include focused automated tests or a documented manual verification
  procedure; crash recovery MUST be exercised by terminating the process and
  confirming native icons return.
- Performance-sensitive paths (icon enumeration, icon extraction, drag
  feedback) MUST avoid blocking the UI thread and MUST define bounded timeouts
  for Shell calls.
- Pull requests and reviews MUST state which constitution principles apply and
  how compliance was verified. Complexity or new dependencies MUST be justified
  against the simplest viable design.

## Governance

This constitution governs product and engineering decisions for Icon Nest. If
another project document conflicts with it, the conflict MUST be resolved by
amending the lower-level document or by following the amendment process below
before implementation proceeds.

Amendments MUST be made in this file and MUST include the reason, affected
principles, and any migration needed for existing behavior. The project owner
MUST approve amendments before they govern implementation. Each amendment MUST
update the version and last-amended date.

Constitution versions use semantic versioning. A MAJOR version removes or
changes an existing principle in a way that breaks prior requirements. A MINOR
version adds a principle or materially expands governance. A PATCH version
clarifies wording without changing requirements. The ratification date records
the original adoption date and MUST remain unchanged by later amendments.

Every feature plan and code review MUST identify relevant principles and verify
compliance. Reviewers MUST require a documented exception before accepting a
conflict. If a principle is not applicable, the plan or review MUST state why.

**Version**: 1.0.0 | **Ratified**: 2026-12-21 | **Last Amended**: 2026-12-21
