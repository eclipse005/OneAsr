------------------------ MODULE HistoryMotionLifecycle ------------------------
(*
  Formal TLA+ model of OneAsr's History Multi-Select / Single-Delete Confirm
  + Progress Tween Job Boundary + Status Presence Continuity.

  Covers:
    - crates/oneasr/src/app/history.rs
    - crates/oneasr/src/ui/mod.rs (progress_tween)
    - crates/oneasr/src/ui/chrome.rs (status_presence)
*)
EXTENDS Naturals, FiniteSets, TLC

CONSTANTS
    Entries,    \* e.g. {"h1", "h2"}
    Mode        \* "buggy" or "fixed"

VARIABLES
    \* 1. History selection & single-row delete confirmation
    checked,            \* SUBSET Entries
    savedChecked,       \* SUBSET Entries (snapshot before opening single-row delete dialog)
    deleteDialogOpen,   \* BOOLEAN
    deleteTarget,       \* Entries \cup {"None"}
    selectionClobbered, \* BOOLEAN

    \* 2. Progress tween across consecutive jobs
    tweenJobId,         \* 0..2
    tweenValue,         \* 0..100
    backwardsAnim,      \* BOOLEAN

    \* 3. Status presence across batch run
    presenceHasNotice,  \* BOOLEAN
    noticeLive,         \* BOOLEAN
    inBatchRun,         \* BOOLEAN
    staleNoticeFlash    \* BOOLEAN

vars == <<
    checked, savedChecked, deleteDialogOpen, deleteTarget, selectionClobbered,
    tweenJobId, tweenValue, backwardsAnim,
    presenceHasNotice, noticeLive, inBatchRun, staleNoticeFlash
>>

Init ==
    /\ checked = {"h1"}
    /\ savedChecked = {"h1"}
    /\ deleteDialogOpen = FALSE
    /\ deleteTarget = "None"
    /\ selectionClobbered = FALSE
    /\ tweenJobId = 1
    /\ tweenValue = 95
    /\ backwardsAnim = FALSE
    /\ presenceHasNotice = TRUE
    /\ noticeLive = TRUE
    /\ inBatchRun = FALSE
    /\ staleNoticeFlash = FALSE

\* Open single-row delete confirm for h2 while h1 is checked
OpenSingleDelete(e) ==
    /\ ~deleteDialogOpen
    /\ deleteDialogOpen' = TRUE
    /\ deleteTarget' = e
    /\ savedChecked' = checked
    /\ IF Mode = "fixed"
       THEN \* Fixed: dialog captures target ID WITHOUT mutating `checked`!
            checked' = checked
       ELSE \* Buggy: prepare_delete_single clears `checked` and inserts `e` BEFORE confirmation!
            checked' = {e}
    /\ UNCHANGED <<selectionClobbered, tweenJobId, tweenValue, backwardsAnim,
                   presenceHasNotice, noticeLive, inBatchRun, staleNoticeFlash>>

CancelSingleDelete ==
    /\ deleteDialogOpen
    /\ deleteDialogOpen' = FALSE
    /\ deleteTarget' = "None"
    /\ selectionClobbered' = (checked /= savedChecked)
    /\ UNCHANGED <<checked, savedChecked, tweenJobId, tweenValue, backwardsAnim,
                   presenceHasNotice, noticeLive, inBatchRun, staleNoticeFlash>>

\* Back-to-back job starts before a UI frame renders with None
NextJobStartsAtZero ==
    /\ tweenJobId = 1
    /\ tweenJobId' = 2
    /\ IF Mode = "fixed"
       THEN \* Fixed: keyed by running_id / job_id -> snaps cleanly to 0 for new job
            /\ tweenValue' = 0
            /\ backwardsAnim' = FALSE
       ELSE \* Buggy: only checks fraction != progress_target -> retargets 95 -> 0 backwards!
            /\ tweenValue' = 0
            /\ backwardsAnim' = (tweenValue > 0)
    /\ UNCHANGED <<checked, savedChecked, deleteDialogOpen, deleteTarget, selectionClobbered,
                   presenceHasNotice, noticeLive, inBatchRun, staleNoticeFlash>>

\* Enter batch run, notice expires during run, exit batch run
EnterBatchAndExpireNotice ==
    /\ ~inBatchRun
    /\ presenceHasNotice
    /\ inBatchRun' = TRUE
    /\ noticeLive' = FALSE
    /\ presenceHasNotice' = IF Mode = "fixed" THEN FALSE ELSE presenceHasNotice
    /\ UNCHANGED <<checked, savedChecked, deleteDialogOpen, deleteTarget, selectionClobbered,
                   tweenJobId, tweenValue, backwardsAnim, staleNoticeFlash>>

ExitBatchRun ==
    /\ inBatchRun
    /\ inBatchRun' = FALSE
    /\ staleNoticeFlash' = (presenceHasNotice /\ ~noticeLive)
    /\ presenceHasNotice' = FALSE
    /\ UNCHANGED <<checked, savedChecked, deleteDialogOpen, deleteTarget, selectionClobbered,
                   tweenJobId, tweenValue, backwardsAnim, noticeLive>>

Next ==
    \/ \E e \in Entries : OpenSingleDelete(e)
    \/ CancelSingleDelete
    \/ NextJobStartsAtZero
    \/ EnterBatchAndExpireNotice
    \/ ExitBatchRun

Spec == Init /\ [][Next]_vars

--------------------------------------------------------------------------------
\* SAFETY INVARIANTS
InvCancelDeletePreservesSelection == ~selectionClobbered
InvNoBackwardsProgressOnNewJob == ~backwardsAnim
InvNoStalePresenceFlash == ~staleNoticeFlash

AllInvariants ==
    /\ InvCancelDeletePreservesSelection
    /\ InvNoBackwardsProgressOnNewJob
    /\ InvNoStalePresenceFlash
================================================================================
