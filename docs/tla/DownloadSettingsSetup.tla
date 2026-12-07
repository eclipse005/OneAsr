------------------------ MODULE DownloadSettingsSetup ------------------------
(*
  Formal TLA+ model of OneAsr's Model Downloads + Settings Dual-View Persistence
  + Multi-Area Dirty Hint Navigation + Setup Wizard + Window/Tray/Quit Lifecycle.

  Covers:
    - crates/oneasr-core/src/settings.rs
    - crates/oneasr-core/src/model/download.rs & http.rs
    - crates/oneasr/src/app/download.rs
    - crates/oneasr/src/app/settings.rs
    - crates/oneasr/src/app/setup.rs & ui/setup.rs
    - crates/oneasr/src/app/mod.rs & main.rs & tray.rs
*)
EXTENDS Naturals, FiniteSets, TLC

CONSTANTS
    Mode        \* "buggy" or "fixed"

Screens == {"Queue", "Settings", "Hotwords", "Transcript"}
DirVals == {"Default", "Custom"}

VARIABLES
    \* 1. Settings SenseVoice dual-view & failed immediate-save rollback
    svModelDir,         \* DirVals (persisted model_dirs["SenseVoiceSmall"])
    svShadowDir,        \* DirVals (sensevoice_model_dir shadow field)
    svDesiredDir,       \* DirVals (what user explicitly asked for)
    svSavedDiverged,    \* BOOLEAN
    settingsDirty,      \* BOOLEAN
    settingsDiverged,   \* BOOLEAN (current != snapshot while dirty == FALSE)
    unrelatedCommitted, \* BOOLEAN (Setup silently committed dirty settings)

    \* 2. Download + Setup errors + dir change during download
    dlState,            \* "Idle" | "Downloading" | "Cancelling"
    dlTargetDir,        \* DirVals
    activeModelDir,     \* DirVals
    setupError,         \* BOOLEAN
    orphanedDownload,   \* BOOLEAN
    maskedRetryOrReady, \* BOOLEAN

    \* 3. Multi-area dirty hint + go_dirty_target
    screen,             \* Screens
    hotwordsDirty,      \* BOOLEAN
    goTargetNoOp,       \* BOOLEAN

    \* 4. Window / Tray / Quit lifecycle
    trayInstalled,      \* BOOLEAN
    closeToTray,        \* BOOLEAN
    windowState,        \* "Visible" | "HiddenToTray" | "Quit"
    trayShutdownCalled, \* BOOLEAN
    downloadCancelledOnQuit \* BOOLEAN

vars == <<
    svModelDir, svShadowDir, svDesiredDir, svSavedDiverged,
    settingsDirty, settingsDiverged, unrelatedCommitted,
    dlState, dlTargetDir, activeModelDir, setupError,
    orphanedDownload, maskedRetryOrReady,
    screen, hotwordsDirty, goTargetNoOp,
    trayInstalled, closeToTray, windowState,
    trayShutdownCalled, downloadCancelledOnQuit
>>

Init ==
    /\ svModelDir = "Default"
    /\ svShadowDir = "Default"
    /\ svDesiredDir = "Default"
    /\ svSavedDiverged = FALSE
    /\ settingsDirty = FALSE
    /\ settingsDiverged = FALSE
    /\ unrelatedCommitted = FALSE
    /\ dlState = "Idle"
    /\ dlTargetDir = "Default"
    /\ activeModelDir = "Default"
    /\ setupError = FALSE
    /\ orphanedDownload = FALSE
    /\ maskedRetryOrReady = FALSE
    /\ screen = "Settings"
    /\ hotwordsDirty = FALSE
    /\ goTargetNoOp = FALSE
    /\ trayInstalled \in {TRUE, FALSE}
    /\ closeToTray \in {TRUE, FALSE}
    /\ windowState = "Visible"
    /\ trayShutdownCalled = FALSE
    /\ downloadCancelledOnQuit = FALSE

\* 1A. User sets custom SenseVoice dir then saves
SetSenseVoiceDir(d) ==
    /\ svDesiredDir' = d
    /\ svModelDir' = d
    /\ svShadowDir' = IF Mode = "fixed" THEN d ELSE svShadowDir \* Buggy: forgot shadow field!
    /\ UNCHANGED <<svSavedDiverged, settingsDirty, settingsDiverged, unrelatedCommitted,
                   dlState, dlTargetDir, activeModelDir, setupError,
                   orphanedDownload, maskedRetryOrReady,
                   screen, hotwordsDirty, goTargetNoOp,
                   trayInstalled, closeToTray, windowState,
                   trayShutdownCalled, downloadCancelledOnQuit>>

SaveNormalizeSettings ==
    /\ LET normalized == IF Mode = "fixed" THEN svModelDir ELSE svShadowDir
       IN
       /\ svModelDir' = normalized
       /\ svShadowDir' = normalized
       /\ svSavedDiverged' = (normalized /= svDesiredDir)
    /\ UNCHANGED <<svDesiredDir, settingsDirty, settingsDiverged, unrelatedCommitted,
                   dlState, dlTargetDir, activeModelDir, setupError,
                   orphanedDownload, maskedRetryOrReady,
                   screen, hotwordsDirty, goTargetNoOp,
                   trayInstalled, closeToTray, windowState,
                   trayShutdownCalled, downloadCancelledOnQuit>>

\* 1B. Edit Settings & Hotwords dirty flags
MakeSettingsDirty ==
    /\ ~settingsDirty
    /\ settingsDirty' = TRUE
    /\ UNCHANGED <<svModelDir, svShadowDir, svDesiredDir, svSavedDiverged,
                   settingsDiverged, unrelatedCommitted,
                   dlState, dlTargetDir, activeModelDir, setupError,
                   orphanedDownload, maskedRetryOrReady,
                   screen, hotwordsDirty, goTargetNoOp,
                   trayInstalled, closeToTray, windowState,
                   trayShutdownCalled, downloadCancelledOnQuit>>

MakeHotwordsDirty ==
    /\ ~hotwordsDirty
    /\ hotwordsDirty' = TRUE
    /\ UNCHANGED <<svModelDir, svShadowDir, svDesiredDir, svSavedDiverged,
                   settingsDirty, settingsDiverged, unrelatedCommitted,
                   dlState, dlTargetDir, activeModelDir, setupError,
                   orphanedDownload, maskedRetryOrReady,
                   screen, goTargetNoOp,
                   trayInstalled, closeToTray, windowState,
                   trayShutdownCalled, downloadCancelledOnQuit>>

\* 1C. Immediate save fails (disk read-only/error)
ImmediateSaveFails ==
    /\ ~settingsDirty
    /\ settingsDiverged' = (Mode = "buggy") \* Fixed rolls back current := snapshot on Err
    /\ UNCHANGED <<svModelDir, svShadowDir, svDesiredDir, svSavedDiverged,
                   settingsDirty, unrelatedCommitted,
                   dlState, dlTargetDir, activeModelDir, setupError,
                   orphanedDownload, maskedRetryOrReady,
                   screen, hotwordsDirty, goTargetNoOp,
                   trayInstalled, closeToTray, windowState,
                   trayShutdownCalled, downloadCancelledOnQuit>>

\* 1D. Setup wizard Skip/Finish while Settings is dirty
SetupFinishWhileDirty ==
    /\ settingsDirty
    /\ unrelatedCommitted' = (Mode = "buggy") \* Fixed saves only setup fields onto snapshot!
    /\ UNCHANGED <<svModelDir, svShadowDir, svDesiredDir, svSavedDiverged,
                   settingsDirty, settingsDiverged,
                   dlState, dlTargetDir, activeModelDir, setupError,
                   orphanedDownload, maskedRetryOrReady,
                   screen, hotwordsDirty, goTargetNoOp,
                   trayInstalled, closeToTray, windowState,
                   trayShutdownCalled, downloadCancelledOnQuit>>

\* 2A. Download lifecycle & Setup error clearing
StartDownload ==
    /\ dlState = "Idle"
    /\ dlState' = "Downloading"
    /\ dlTargetDir' = activeModelDir
    /\ IF Mode = "fixed"
       THEN /\ setupError' = FALSE
            /\ maskedRetryOrReady' = FALSE
       ELSE /\ setupError' = setupError
            /\ maskedRetryOrReady' = setupError \* Buggy: stale error masks retry progress bar!
    /\ UNCHANGED <<svModelDir, svShadowDir, svDesiredDir, svSavedDiverged,
                   settingsDirty, settingsDiverged, unrelatedCommitted,
                   activeModelDir, orphanedDownload,
                   screen, hotwordsDirty, goTargetNoOp,
                   trayInstalled, closeToTray, windowState,
                   trayShutdownCalled, downloadCancelledOnQuit>>

DownloadFail ==
    /\ dlState = "Downloading"
    /\ dlState' = "Idle"
    /\ setupError' = TRUE
    /\ UNCHANGED <<svModelDir, svShadowDir, svDesiredDir, svSavedDiverged,
                   settingsDirty, settingsDiverged, unrelatedCommitted,
                   dlTargetDir, activeModelDir, orphanedDownload, maskedRetryOrReady,
                   screen, hotwordsDirty, goTargetNoOp,
                   trayInstalled, closeToTray, windowState,
                   trayShutdownCalled, downloadCancelledOnQuit>>

DownloadComplete ==
    /\ dlState = "Downloading"
    /\ dlState' = "Idle"
    /\ setupError' = FALSE
    /\ orphanedDownload' = (dlTargetDir /= activeModelDir)
    /\ UNCHANGED <<svModelDir, svShadowDir, svDesiredDir, svSavedDiverged,
                   settingsDirty, settingsDiverged, unrelatedCommitted,
                   dlTargetDir, activeModelDir, maskedRetryOrReady,
                   screen, hotwordsDirty, goTargetNoOp,
                   trayInstalled, closeToTray, windowState,
                   trayShutdownCalled, downloadCancelledOnQuit>>

ChangeModelDir ==
    /\ IF Mode = "fixed"
       THEN dlState = "Idle" \* Fixed: reject model dir change while downloading
       ELSE TRUE             \* Buggy: allows dir change mid-download!
    /\ activeModelDir' = IF activeModelDir = "Default" THEN "Custom" ELSE "Default"
    /\ setupError' = IF Mode = "fixed" THEN FALSE ELSE setupError
    /\ maskedRetryOrReady' = IF Mode = "fixed" THEN FALSE ELSE setupError
    /\ UNCHANGED <<svModelDir, svShadowDir, svDesiredDir, svSavedDiverged,
                   settingsDirty, settingsDiverged, unrelatedCommitted,
                   dlState, dlTargetDir, orphanedDownload,
                   screen, hotwordsDirty, goTargetNoOp,
                   trayInstalled, closeToTray, windowState,
                   trayShutdownCalled, downloadCancelledOnQuit>>

\* 3. Multi-area dirty hint click ("Go save" while on Settings and Hotwords is also dirty)
ClickGoDirtyTarget ==
    /\ settingsDirty /\ hotwordsDirty
    /\ screen = "Settings"
    /\ IF Mode = "fixed"
       THEN \* Fixed: skip already-current screen and jump to the OTHER dirty screen (Hotwords)!
            /\ screen' = "Hotwords"
            /\ goTargetNoOp' = FALSE
       ELSE \* Buggy: always picks Settings first -> no-op when already on Settings!
            /\ screen' = "Settings"
            /\ goTargetNoOp' = TRUE
    /\ UNCHANGED <<svModelDir, svShadowDir, svDesiredDir, svSavedDiverged,
                   settingsDirty, settingsDiverged, unrelatedCommitted,
                   dlState, dlTargetDir, activeModelDir, setupError,
                   orphanedDownload, maskedRetryOrReady,
                   hotwordsDirty,
                   trayInstalled, closeToTray, windowState,
                   trayShutdownCalled, downloadCancelledOnQuit>>

\* 4. Window close -> HideToTray vs Quit
CloseWindow ==
    /\ windowState = "Visible"
    /\ IF closeToTray /\ (Mode = "buggy" \/ trayInstalled)
       THEN /\ windowState' = "HiddenToTray"
            /\ UNCHANGED <<trayShutdownCalled, downloadCancelledOnQuit>>
       ELSE /\ windowState' = "Quit"
            /\ trayShutdownCalled' = (Mode = "fixed")
            /\ downloadCancelledOnQuit' = (Mode = "fixed" \/ dlState = "Idle")
    /\ UNCHANGED <<svModelDir, svShadowDir, svDesiredDir, svSavedDiverged,
                   settingsDirty, settingsDiverged, unrelatedCommitted,
                   dlState, dlTargetDir, activeModelDir, setupError,
                   orphanedDownload, maskedRetryOrReady,
                   screen, hotwordsDirty, goTargetNoOp,
                   trayInstalled, closeToTray>>

Next ==
    \/ \E d \in DirVals : SetSenseVoiceDir(d)
    \/ SaveNormalizeSettings
    \/ MakeSettingsDirty
    \/ MakeHotwordsDirty
    \/ ImmediateSaveFails
    \/ SetupFinishWhileDirty
    \/ StartDownload
    \/ DownloadFail
    \/ DownloadComplete
    \/ ChangeModelDir
    \/ ClickGoDirtyTarget
    \/ CloseWindow

Spec == Init /\ [][Next]_vars

--------------------------------------------------------------------------------
\* SAFETY INVARIANTS
InvSenseVoiceDirPreserved == ~svSavedDiverged
InvFailedSaveNeverDiverges == ~settingsDiverged
InvSetupNeverCommitsUnrelatedDirty == ~unrelatedCommitted
InvNoOrphanedDownload == ~orphanedDownload
InvSetupErrorNeverMasksRetryOrReady == ~maskedRetryOrReady
InvGoDirtyTargetAlwaysNavigates == ~goTargetNoOp
InvHiddenRequiresTray == (windowState = "HiddenToTray") => trayInstalled
InvQuitCleansTrayAndDownloads ==
    (windowState = "Quit") => (trayShutdownCalled /\ downloadCancelledOnQuit)

AllInvariants ==
    /\ InvSenseVoiceDirPreserved
    /\ InvFailedSaveNeverDiverges
    /\ InvSetupNeverCommitsUnrelatedDirty
    /\ InvNoOrphanedDownload
    /\ InvSetupErrorNeverMasksRetryOrReady
    /\ InvGoDirtyTargetAlwaysNavigates
    /\ InvHiddenRequiresTray
    /\ InvQuitCleansTrayAndDownloads
================================================================================
