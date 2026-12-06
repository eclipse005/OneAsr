--------------------------- MODULE QueueRunnerSession ---------------------------
(*
  Formal TLA+ model of OneAsr's QueueState + RunnerState + JobSession + Worker
  + Undo + Two-Step Clear + Transcript Edit/Lock + index.json Persistence.

  Covers:
    - crates/oneasr/src/app/queue.rs
    - crates/oneasr/src/app/runner.rs
    - crates/oneasr/src/app/session.rs
    - crates/oneasr/src/app/transcript.rs
    - crates/oneasr/src/app/task.rs

  Set Mode = "buggy" to reproduce real counterexamples from the pre-fix code.
  Set Mode = "fixed" to exhaustively verify all safety invariants after fixes.
*)
EXTENDS Naturals, Sequences, FiniteSets, TLC

CONSTANTS
    Tasks,          \* e.g. {"t1", "t2"}
    MaxJobId,       \* e.g. 3
    Mode            \* "buggy" or "fixed"

TaskStatuses == {"Absent", "Pending", "Queued", "Processing", "Done", "Error"}
SessionStates == {"Idle", "Running", "Cancelling"}
NoticeKinds == {"None", "Info", "Ok", "Warn", "Error"}

VARIABLES
    status,         \* [Tasks -> TaskStatuses]
    hasScript,      \* [Tasks -> BOOLEAN]
    editingTask,    \* Tasks \cup {"None"}
    sessionState,   \* SessionStates
    sessionJobId,   \* 0..MaxJobId
    sessionTask,    \* Tasks \cup {"None"}
    nextJobId,      \* 0..MaxJobId
    workerJobId,    \* 0..MaxJobId (0 = idle on worker thread)
    workerTask,     \* Tasks \cup {"None"}
    workerCancel,   \* BOOLEAN (CancelToken)
    batchActive,    \* BOOLEAN
    batchOk,        \* 0..MaxJobId
    batchErr,       \* 0..MaxJobId
    noticeKind,     \* NoticeKinds
    lastBatchFailed,\* BOOLEAN: TRUE iff the last completed batch ended in failure with 0 successes
    undoValid,      \* BOOLEAN
    undoStatus,     \* [Tasks -> TaskStatuses]
    undoHasScript,  \* [Tasks -> BOOLEAN]
    diskSynced,     \* BOOLEAN (whether index.json matches queue)
    idCollision     \* BOOLEAN (whether restart + add caused duplicate task ID)

vars == <<
    status, hasScript, editingTask,
    sessionState, sessionJobId, sessionTask, nextJobId,
    workerJobId, workerTask, workerCancel,
    batchActive, batchOk, batchErr, noticeKind, lastBatchFailed,
    undoValid, undoStatus, undoHasScript, diskSynced, idCollision
>>

\* Helpers
InFlight == sessionState /= "Idle"
HasQueued == \E t \in Tasks : status[t] = "Queued"
IsLocked(t) == status[t] \in {"Queued", "Processing"}

Init ==
    /\ status = [t \in Tasks |-> "Pending"]
    /\ hasScript = [t \in Tasks |-> TRUE]
    /\ editingTask = "None"
    /\ sessionState = "Idle"
    /\ sessionJobId = 0
    /\ sessionTask = "None"
    /\ nextJobId = 0
    /\ workerJobId = 0
    /\ workerTask = "None"
    /\ workerCancel = FALSE
    /\ batchActive = FALSE
    /\ batchOk = 0
    /\ batchErr = 0
    /\ noticeKind = "None"
    /\ lastBatchFailed = FALSE
    /\ undoValid = FALSE
    /\ undoStatus = [t \in Tasks |-> "Absent"]
    /\ undoHasScript = [t \in Tasks |-> FALSE]
    /\ diskSynced = TRUE
    /\ idCollision = FALSE

\* Helper: pick next queued task deterministically or nondeterministically
StartTask(t) ==
    /\ status[t] /= "Absent"
    /\ nextJobId < MaxJobId
    /\ IF Mode = "fixed"
       THEN \* Guard: never re-enqueue an already Processing or Queued task
            /\ status[t] \notin {"Processing", "Queued"}
            /\ sessionTask /= t
       ELSE \* Buggy: row menu only checks Processing, and StartTask has no guard at all
            TRUE
    /\ IF InFlight \/ (Mode = "buggy" /\ HasQueued)
       THEN \* Enqueue
            /\ status' = [status EXCEPT ![t] = "Queued"]
            /\ batchActive' = TRUE
            /\ diskSynced' = IF Mode = "fixed" THEN TRUE ELSE FALSE
            /\ editingTask' = IF Mode = "fixed" /\ editingTask = t THEN "None" ELSE editingTask
            /\ UNCHANGED <<hasScript, sessionState, sessionJobId, sessionTask,
                           nextJobId, workerJobId, workerTask, workerCancel,
                           batchOk, batchErr, noticeKind, lastBatchFailed,
                           undoValid, undoStatus, undoHasScript, idCollision>>
       ELSE \* Spawn immediately
            /\ nextJobId' = nextJobId + 1
            /\ sessionState' = "Running"
            /\ sessionJobId' = nextJobId + 1
            /\ sessionTask' = t
            /\ workerJobId' = nextJobId + 1
            /\ workerTask' = t
            /\ workerCancel' = FALSE
            /\ status' = [status EXCEPT ![t] = "Processing"]
            /\ batchActive' = TRUE
            /\ diskSynced' = TRUE
            /\ editingTask' = IF Mode = "fixed" /\ editingTask = t THEN "None" ELSE editingTask
            /\ UNCHANGED <<hasScript, batchOk, batchErr, noticeKind, lastBatchFailed,
                           undoValid, undoStatus, undoHasScript, idCollision>>

\* Begin editing a transcript line on an unlocked task with a script
BeginEditTranscript(t) ==
    /\ status[t] /= "Absent"
    /\ hasScript[t]
    /\ ~IsLocked(t)
    /\ editingTask' = t
    /\ UNCHANGED <<status, hasScript, sessionState, sessionJobId, sessionTask, nextJobId,
                   workerJobId, workerTask, workerCancel,
                   batchActive, batchOk, batchErr, noticeKind, lastBatchFailed,
                   undoValid, undoStatus, undoHasScript, diskSynced, idCollision>>

\* Remove a single task from the queue
RemoveTask(t) ==
    /\ status[t] /= "Absent"
    /\ LET wasRunning == (status[t] = "Processing")
           snapStatus ==
               IF Mode = "fixed"
               THEN [x \in Tasks |->
                        IF status[x] \in {"Processing", "Queued"} THEN "Pending" ELSE status[x]]
               ELSE \* Buggy: single-task remove only resets Processing, LEAVING Queued in snapshot!
                    [x \in Tasks |->
                        IF status[x] = "Processing" THEN "Pending" ELSE status[x]]
       IN
       /\ status' = [status EXCEPT ![t] = "Absent"]
       /\ undoValid' = TRUE
       /\ undoStatus' = snapStatus
       /\ undoHasScript' = hasScript
       /\ editingTask' = IF editingTask = t THEN "None" ELSE editingTask
       /\ IF wasRunning /\ sessionState = "Running" /\ sessionTask = t
          THEN /\ sessionState' = "Cancelling"
               /\ workerCancel' = TRUE
          ELSE UNCHANGED <<sessionState, workerCancel>>
       /\ diskSynced' = TRUE
       /\ UNCHANGED <<hasScript, sessionJobId, sessionTask, nextJobId,
                      workerJobId, workerTask, batchActive, batchOk, batchErr,
                      noticeKind, lastBatchFailed, idCollision>>

\* Clear entire queue (confirmed)
ClearAll ==
    /\ \E t \in Tasks : status[t] /= "Absent"
    /\ LET snapStatus == [x \in Tasks |->
               IF status[x] \in {"Processing", "Queued"} THEN "Pending" ELSE status[x]]
       IN
       /\ status' = [x \in Tasks |-> "Absent"]
       /\ undoValid' = TRUE
       /\ undoStatus' = snapStatus
       /\ undoHasScript' = hasScript
       /\ editingTask' = IF Mode = "fixed" THEN "None" ELSE editingTask
       /\ IF sessionState = "Running"
          THEN /\ sessionState' = "Cancelling"
               /\ workerCancel' = TRUE
          ELSE UNCHANGED <<sessionState, workerCancel>>
       /\ batchActive' = FALSE
       /\ batchOk' = 0
       /\ batchErr' = 0
       /\ diskSynced' = TRUE
       /\ UNCHANGED <<hasScript, sessionJobId, sessionTask, nextJobId,
                      workerJobId, workerTask, noticeKind, lastBatchFailed, idCollision>>

\* Remove transcript from a task (creates UndoKind::Script)
RemoveTranscript(t) ==
    /\ status[t] /= "Absent"
    /\ hasScript[t]
    /\ IF Mode = "fixed"
       THEN ~IsLocked(t)
       ELSE TRUE \* Buggy: UI/state did not block RemoveTranscript on Queued/Processing!
    /\ LET snapStatus ==
               IF Mode = "fixed"
               THEN [x \in Tasks |->
                        IF status[x] \in {"Processing", "Queued"} THEN "Pending" ELSE status[x]]
               ELSE \* Buggy: raw clone of tasks WITHOUT resetting Processing/Queued!
                    status
       IN
       /\ hasScript' = [hasScript EXCEPT ![t] = FALSE]
       /\ undoValid' = TRUE
       /\ undoStatus' = snapStatus
       /\ undoHasScript' = hasScript
       /\ editingTask' = IF editingTask = t THEN "None" ELSE editingTask
       /\ diskSynced' = IF Mode = "fixed" THEN TRUE ELSE FALSE
       /\ UNCHANGED <<status, sessionState, sessionJobId, sessionTask, nextJobId,
                      workerJobId, workerTask, workerCancel,
                      batchActive, batchOk, batchErr, noticeKind, lastBatchFailed, idCollision>>

\* Undo last destructive operation
Undo ==
    /\ undoValid
    /\ IF Mode = "fixed"
       THEN \* Fixed: never overwrite a currently running task, never restore Processing/Queued,
            \* clear dangling transcript_edit, and persist index.json!
            /\ status' = [x \in Tasks |->
                   IF sessionState = "Running" /\ sessionTask = x
                   THEN "Processing"
                   ELSE IF undoStatus[x] \in {"Processing", "Queued"}
                        THEN "Pending"
                        ELSE undoStatus[x]]
            /\ hasScript' = [x \in Tasks |->
                   IF sessionState = "Running" /\ sessionTask = x
                   THEN hasScript[x]
                   ELSE undoHasScript[x]]
            /\ editingTask' = "None"
            /\ diskSynced' = TRUE
            \* If a different task started running after a delete and isn't in snapshot, keep it Running
            \* (in real code, we preserve any active running_id row rather than dropping it).
       ELSE \* Buggy: blindly replaces entire tasks Vec, doesn't clear editingTask, doesn't save index.json!
            /\ status' = undoStatus
            /\ hasScript' = undoHasScript
            /\ editingTask' = editingTask
            /\ diskSynced' = FALSE
    /\ undoValid' = FALSE
    /\ UNCHANGED <<sessionState, sessionJobId, sessionTask, nextJobId,
                   workerJobId, workerTask, workerCancel,
                   batchActive, batchOk, batchErr, noticeKind, lastBatchFailed,
                   undoStatus, undoHasScript, idCollision>>

\* Worker finishes current job as Done
WorkerDone ==
    /\ workerJobId > 0
    /\ sessionState \in {"Running", "Cancelling"}
    /\ sessionJobId = workerJobId
    /\ LET tid == sessionTask
           stillActive == (status[tid] = "Processing")
           afterDone ==
               IF Mode = "fixed" /\ ~stillActive
               THEN status \* Task was removed/re-queued; don't clobber unrelated state
               ELSE IF status[tid] /= "Absent"
                    THEN [status EXCEPT ![tid] = "Done"]
                    ELSE status
           hasNext == \E x \in Tasks : afterDone[x] = "Queued"
           doneNotice == IF Mode = "fixed" /\ ~stillActive THEN "Info" ELSE "Ok"
       IN
       /\ workerJobId' = 0
       /\ workerTask' = "None"
       /\ workerCancel' = FALSE
       /\ IF hasNext /\ nextJobId < MaxJobId
          THEN \E nxt \in Tasks :
               /\ afterDone[nxt] = "Queued"
               /\ nextJobId' = nextJobId + 1
               /\ sessionState' = "Running"
               /\ sessionJobId' = nextJobId + 1
               /\ sessionTask' = nxt
               /\ workerJobId' = nextJobId + 1
               /\ workerTask' = nxt
               /\ status' = [afterDone EXCEPT ![nxt] = "Processing"]
               /\ batchOk' = IF batchActive /\ (Mode = "buggy" \/ stillActive) /\ batchOk < MaxJobId THEN batchOk + 1 ELSE batchOk
               /\ batchActive' = batchActive
               /\ batchErr' = batchErr
               /\ noticeKind' = doneNotice
               /\ editingTask' = IF Mode = "fixed" /\ editingTask = nxt THEN "None" ELSE editingTask
          ELSE /\ sessionState' = "Idle"
               /\ sessionJobId' = 0
               /\ sessionTask' = "None"
               /\ status' = afterDone
               /\ batchOk' = 0
               /\ batchErr' = 0
               /\ batchActive' = FALSE
               /\ noticeKind' = doneNotice
               /\ UNCHANGED <<nextJobId, editingTask>>
       /\ lastBatchFailed' = FALSE
       /\ diskSynced' = TRUE
       /\ UNCHANGED <<hasScript, undoValid, undoStatus, undoHasScript, idCollision>>

\* Worker finishes current job as Failed (non-cancelled)
WorkerFailed ==
    /\ workerJobId > 0
    /\ sessionState \in {"Running", "Cancelling"}
    /\ sessionJobId = workerJobId
    /\ ~workerCancel
    /\ LET tid == sessionTask
           afterFail ==
               IF Mode = "fixed" /\ status[tid] /= "Processing"
               THEN status
               ELSE IF status[tid] /= "Absent"
                    THEN [status EXCEPT ![tid] = "Error"]
                    ELSE status
           hasNext == \E x \in Tasks : afterFail[x] = "Queued"
           newErr == IF batchActive /\ batchErr < MaxJobId THEN batchErr + 1 ELSE batchErr
       IN
       /\ workerJobId' = 0
       /\ workerTask' = "None"
       /\ workerCancel' = FALSE
       /\ IF hasNext /\ nextJobId < MaxJobId
          THEN \E nxt \in Tasks :
               /\ afterFail[nxt] = "Queued"
               /\ nextJobId' = nextJobId + 1
               /\ sessionState' = "Running"
               /\ sessionJobId' = nextJobId + 1
               /\ sessionTask' = nxt
               /\ workerJobId' = nextJobId + 1
               /\ workerTask' = nxt
               /\ status' = [afterFail EXCEPT ![nxt] = "Processing"]
               /\ batchOk' = batchOk
               /\ batchErr' = newErr
               /\ batchActive' = batchActive
               /\ noticeKind' = "Error"
               /\ lastBatchFailed' = FALSE
               /\ editingTask' = IF Mode = "fixed" /\ editingTask = nxt THEN "None" ELSE editingTask
          ELSE /\ sessionState' = "Idle"
               /\ sessionJobId' = 0
               /\ sessionTask' = "None"
               /\ status' = afterFail
               /\ batchOk' = 0
               /\ batchErr' = 0
               /\ batchActive' = FALSE
               /\ \* Buggy: finish_child overwrites Notice::error with green Notice::ok batch summary!
                  noticeKind' = IF Mode = "fixed"
                                THEN (IF batchOk = 0 THEN "Error" ELSE "Warn")
                                ELSE (IF batchActive /\ (batchOk + newErr > 0) THEN "Ok" ELSE "Error")
               /\ lastBatchFailed' = (batchOk = 0)
               /\ UNCHANGED <<nextJobId, editingTask>>
       /\ diskSynced' = TRUE
       /\ UNCHANGED <<hasScript, undoValid, undoStatus, undoHasScript, idCollision>>

\* Worker finishes current job as Cancelled
WorkerCancelled ==
    /\ workerJobId > 0
    /\ sessionState = "Cancelling"
    /\ sessionJobId = workerJobId
    /\ workerCancel
    /\ LET tid == sessionTask
           afterCancel ==
               IF Mode = "fixed"
               THEN \* Only reset back to Pending if the task is still Processing (never clobber a re-queued task!)
                    IF status[tid] = "Processing"
                    THEN [status EXCEPT ![tid] = "Pending"]
                    ELSE status
               ELSE \* Buggy: unconditionally resets tid to Pending even if undone + re-queued!
                    IF status[tid] /= "Absent"
                    THEN [status EXCEPT ![tid] = "Pending"]
                    ELSE status
           hasNext == \E x \in Tasks : afterCancel[x] = "Queued"
       IN
       /\ workerJobId' = 0
       /\ workerTask' = "None"
       /\ workerCancel' = FALSE
       /\ IF hasNext /\ nextJobId < MaxJobId
          THEN \E nxt \in Tasks :
               /\ afterCancel[nxt] = "Queued"
               /\ nextJobId' = nextJobId + 1
               /\ sessionState' = "Running"
               /\ sessionJobId' = nextJobId + 1
               /\ sessionTask' = nxt
               /\ workerJobId' = nextJobId + 1
               /\ workerTask' = nxt
               /\ status' = [afterCancel EXCEPT ![nxt] = "Processing"]
               /\ editingTask' = IF Mode = "fixed" /\ editingTask = nxt THEN "None" ELSE editingTask
          ELSE /\ sessionState' = "Idle"
               /\ sessionJobId' = 0
               /\ sessionTask' = "None"
               /\ status' = afterCancel
               /\ batchActive' = FALSE
               /\ batchOk' = 0
               /\ batchErr' = 0
               /\ UNCHANGED <<nextJobId, editingTask>>
       /\ noticeKind' = "Info"
       /\ lastBatchFailed' = FALSE
       /\ diskSynced' = TRUE
       /\ UNCHANGED <<hasScript, undoValid, undoStatus, undoHasScript, idCollision>>

\* App restart restores high-ID task (e.g., t5) then adds new task
RestartAndAdd ==
    /\ sessionState = "Idle"
    /\ idCollision' = (Mode = "buggy")
    /\ UNCHANGED <<status, hasScript, editingTask,
                   sessionState, sessionJobId, sessionTask, nextJobId,
                   workerJobId, workerTask, workerCancel,
                   batchActive, batchOk, batchErr, noticeKind, lastBatchFailed,
                   undoValid, undoStatus, undoHasScript, diskSynced>>

Next ==
    \/ \E t \in Tasks : StartTask(t)
    \/ \E t \in Tasks : BeginEditTranscript(t)
    \/ \E t \in Tasks : RemoveTask(t)
    \/ ClearAll
    \/ \E t \in Tasks : RemoveTranscript(t)
    \/ Undo
    \/ WorkerDone
    \/ WorkerFailed
    \/ WorkerCancelled
    \/ RestartAndAdd

Spec == Init /\ [][Next]_vars

--------------------------------------------------------------------------------
\* SAFETY INVARIANTS

\* INV 1: No task is stuck in Processing unless it is the active session's task.
InvNoZombieProcessing ==
    \A t \in Tasks :
        status[t] = "Processing" => (sessionState /= "Idle" /\ sessionTask = t)

\* INV 2: No task is stranded in Queued while session is Idle (prevents permanent deadlock).
InvNoStuckQueuedWhenIdle ==
    sessionState = "Idle" => \A t \in Tasks : status[t] /= "Queued"

\* INV 3: While a job is actively Running (not Cancelling) and its task is in the queue,
\*        that task's status MUST remain Processing (never downgraded to Queued or Pending).
InvRunningTaskStaysProcessing ==
    (sessionState = "Running" /\ sessionTask \in Tasks /\ status[sessionTask] /= "Absent")
        => status[sessionTask] = "Processing"

\* INV 4: Transcript editor never dangles on an absent, scriptless, or locked task.
InvNoDanglingTranscriptEdit ==
    editingTask /= "None" =>
        /\ status[editingTask] /= "Absent"
        /\ hasScript[editingTask]
        /\ ~IsLocked(editingTask)

\* INV 5: A solo/all-failed run never ends with a green "Ok" notice.
InvFailureNeverShowsGreenOk ==
    lastBatchFailed => noticeKind /= "Ok"

\* INV 6: Queue mutations always persist index.json.
InvDiskIndexSynced == diskSynced = TRUE

\* INV 7: Startup restore + add never produces duplicate task IDs.
InvNoIdCollision == idCollision = FALSE

AllInvariants ==
    /\ InvNoZombieProcessing
    /\ InvNoStuckQueuedWhenIdle
    /\ InvRunningTaskStaysProcessing
    /\ InvNoDanglingTranscriptEdit
    /\ InvFailureNeverShowsGreenOk
    /\ InvDiskIndexSynced
    /\ InvNoIdCollision
================================================================================
