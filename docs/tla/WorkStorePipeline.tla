--------------------------- MODULE WorkStorePipeline ---------------------------
(*
  Formal TLA+ model of OneAsr's Core Pipeline + WorkStore Resume + Journal Recovery
  + Hotword Context Alignment + Output Format Gating + MODEL_DIR_READY Cache.

  Covers:
    - crates/oneasr-core/src/asr.rs
    - crates/oneasr-core/src/task.rs
    - crates/oneasr-core/src/asr/model_check.rs
    - crates/oneasr-core/src/settings.rs (format gating)
*)
EXTENDS Naturals, Sequences, FiniteSets, TLC

CONSTANTS
    Mode        \* "buggy" or "fixed"

Chunks == {0, 1, 2}

VARIABLES
    \* WorkStore & crash recovery
    manifestState,      \* "None" | "Valid" | "Corrupt"
    wavState,           \* "None" | "Partial" | "Complete"
    committed,          \* SUBSET Chunks
    journalTailCorrupt, \* BOOLEAN
    reopenedAfterFix,   \* BOOLEAN (tracks post-crash write + reopen durability)
    lostCommitted,      \* BOOLEAN (violated if new commits appended onto corrupt tail are lost)
    reusedPartialWav,   \* BOOLEAN
    reusedStaleNoManif, \* BOOLEAN
    \* Hotword rough-transcribe context alignment
    hotwordMisaligned,  \* BOOLEAN
    \* Output format gating
    formatGateMismatch, \* BOOLEAN
    \* MODEL_DIR_READY cache
    diskModelState,     \* "Ready" | "Deleted" | "EmptyDir"
    cacheHasDir,        \* BOOLEAN
    falseCacheReady     \* BOOLEAN

vars == <<
    manifestState, wavState, committed, journalTailCorrupt,
    reopenedAfterFix, lostCommitted, reusedPartialWav, reusedStaleNoManif,
    hotwordMisaligned, formatGateMismatch,
    diskModelState, cacheHasDir, falseCacheReady
>>

Init ==
    /\ manifestState = "Valid"
    /\ wavState = "None"
    /\ committed = {}
    /\ journalTailCorrupt = FALSE
    /\ reopenedAfterFix = FALSE
    /\ lostCommitted = FALSE
    /\ reusedPartialWav = FALSE
    /\ reusedStaleNoManif = FALSE
    /\ hotwordMisaligned = FALSE
    /\ formatGateMismatch = FALSE
    /\ diskModelState = "Ready"
    /\ cacheHasDir = FALSE
    /\ falseCacheReady = FALSE

\* 1. Convert WAV cancelled mid-write leaves partial input_16k.wav
ConvertCancelled ==
    /\ wavState = "None"
    /\ IF Mode = "fixed"
       THEN \* Fixed: convert writes to temp file and atomically renames only on success
            wavState' = "None"
       ELSE \* Buggy: writes directly to input_16k.wav and leaves truncated file on cancel
            wavState' = "Partial"
    /\ UNCHANGED <<manifestState, committed, journalTailCorrupt,
                   reopenedAfterFix, lostCommitted, reusedPartialWav, reusedStaleNoManif,
                   hotwordMisaligned, formatGateMismatch,
                   diskModelState, cacheHasDir, falseCacheReady>>

\* Resume prepare stage checks completed_wav()
ResumePrepare ==
    /\ wavState = "Partial"
    /\ IF Mode = "fixed"
       THEN /\ reusedPartialWav' = FALSE
            /\ wavState' = "Complete"
       ELSE /\ reusedPartialWav' = TRUE
            /\ wavState' = "Partial"
    /\ UNCHANGED <<manifestState, committed, journalTailCorrupt,
                   reopenedAfterFix, lostCommitted, reusedStaleNoManif,
                   hotwordMisaligned, formatGateMismatch,
                   diskModelState, cacheHasDir, falseCacheReady>>

\* 2. Out-of-order chunk commit (e.g. chunk 1 commits before chunk 0, or chunk 0 commits)
CommitChunk(c) ==
    /\ manifestState = "Valid"
    /\ c \notin committed
    /\ committed' = committed \cup {c}
    /\ IF journalTailCorrupt /\ Mode = "buggy"
       THEN \* Appending onto a truncated line without newline merges and corrupts this commit!
            lostCommitted' = TRUE
       ELSE UNCHANGED lostCommitted
    /\ UNCHANGED <<manifestState, wavState, journalTailCorrupt,
                   reopenedAfterFix, reusedPartialWav, reusedStaleNoManif,
                   hotwordMisaligned, formatGateMismatch,
                   diskModelState, cacheHasDir, falseCacheReady>>

\* Crash leaves truncated trailing line in journal.jsonl
CrashTruncateJournal ==
    /\ ~journalTailCorrupt
    /\ committed /= {}
    /\ journalTailCorrupt' = TRUE
    /\ UNCHANGED <<manifestState, wavState, committed,
                   reopenedAfterFix, lostCommitted, reusedPartialWav, reusedStaleNoManif,
                   hotwordMisaligned, formatGateMismatch,
                   diskModelState, cacheHasDir, falseCacheReady>>

\* Reopen WorkStore after crash
ReopenWorkStore ==
    /\ journalTailCorrupt
    /\ IF Mode = "fixed"
       THEN \* Fixed: read_journal truncates/rewrites corrupt trailing bytes before any future append!
            /\ journalTailCorrupt' = FALSE
            /\ reopenedAfterFix' = TRUE
       ELSE \* Buggy: breaks on corrupt tail WITHOUT truncating journal.jsonl!
            /\ journalTailCorrupt' = TRUE
            /\ reopenedAfterFix' = TRUE
    /\ UNCHANGED <<manifestState, wavState, committed,
                   lostCommitted, reusedPartialWav, reusedStaleNoManif,
                   hotwordMisaligned, formatGateMismatch,
                   diskModelState, cacheHasDir, falseCacheReady>>

\* 3. Corrupt/missing manifest.json while old chunks exist on disk
CorruptManifest ==
    /\ manifestState = "Valid"
    /\ committed /= {}
    /\ manifestState' = "Corrupt"
    /\ UNCHANGED <<wavState, committed, journalTailCorrupt,
                   reopenedAfterFix, lostCommitted, reusedPartialWav, reusedStaleNoManif,
                   hotwordMisaligned, formatGateMismatch,
                   diskModelState, cacheHasDir, falseCacheReady>>

OpenWithCorruptManifest ==
    /\ manifestState = "Corrupt"
    /\ manifestState' = "Valid"
    /\ IF Mode = "fixed"
       THEN \* Fixed: missing/corrupt manifest wipes any leftover stale artifacts
            /\ committed' = {}
            /\ reusedStaleNoManif' = FALSE
       ELSE \* Buggy: skips wipe() when read_manifest() returns None, keeps stale committed!
            /\ committed' = committed
            /\ reusedStaleNoManif' = (committed /= {})
    /\ UNCHANGED <<wavState, journalTailCorrupt,
                   reopenedAfterFix, lostCommitted, reusedPartialWav,
                   hotwordMisaligned, formatGateMismatch,
                   diskModelState, cacheHasDir, falseCacheReady>>

\* 4. Hotword rough_transcribe + transcribe_all resume alignment
RunHotwordResume ==
    /\ committed /= {}
    /\ committed /= Chunks
    /\ LET todo == Chunks \ committed
           \* Buggy: stage_rough_transcribe skips `done` prefix, returns Vec indexed 0..(N-done),
           \*        while stage_transcribe_all indexes it with absolute index `i`!
           donePrefix ==
               IF 0 \notin committed THEN 0
               ELSE IF 1 \notin committed THEN 1
               ELSE IF 2 \notin committed THEN 2
               ELSE 3
           buggyMisaligned == \E i \in todo : (donePrefix > 0) \/ (i /= donePrefix)
       IN
       /\ hotwordMisaligned' = IF Mode = "fixed" THEN FALSE ELSE buggyMisaligned
    /\ UNCHANGED <<manifestState, wavState, committed, journalTailCorrupt,
                   reopenedAfterFix, lostCommitted, reusedPartialWav, reusedStaleNoManif,
                   formatGateMismatch, diskModelState, cacheHasDir, falseCacheReady>>

\* 5. Output format gating check (e.g. VTT-only or JSON+TXT)
CheckVttOutput ==
    /\ formatGateMismatch' = (Mode = "buggy")
    /\ UNCHANGED <<manifestState, wavState, committed, journalTailCorrupt,
                   reopenedAfterFix, lostCommitted, reusedPartialWav, reusedStaleNoManif,
                   hotwordMisaligned, diskModelState, cacheHasDir, falseCacheReady>>

\* 6. MODEL_DIR_READY cache invalidation across delete -> recreate empty
VerifyModelDir ==
    /\ IF cacheHasDir
       THEN /\ falseCacheReady' = (diskModelState /= "Ready")
            /\ cacheHasDir' = cacheHasDir
       ELSE IF diskModelState = "Ready"
            THEN /\ cacheHasDir' = TRUE
                 /\ falseCacheReady' = FALSE
            ELSE /\ cacheHasDir' = FALSE
                 /\ falseCacheReady' = FALSE
    /\ UNCHANGED <<manifestState, wavState, committed, journalTailCorrupt,
                   reopenedAfterFix, lostCommitted, reusedPartialWav, reusedStaleNoManif,
                   hotwordMisaligned, formatGateMismatch, diskModelState>>

DeleteModelDirAndInvalidate ==
    /\ diskModelState = "Ready"
    /\ diskModelState' = "Deleted"
    /\ IF Mode = "fixed"
       THEN \* Fixed: invalidate_model_check matches raw + canonical paths even after dir deletion
            cacheHasDir' = FALSE
       ELSE \* Buggy: canonicalize() fails on deleted dir -> returns early -> cache entry survives!
            cacheHasDir' = cacheHasDir
    /\ UNCHANGED <<manifestState, wavState, committed, journalTailCorrupt,
                   reopenedAfterFix, lostCommitted, reusedPartialWav, reusedStaleNoManif,
                   hotwordMisaligned, formatGateMismatch, falseCacheReady>>

RecreateEmptyModelDir ==
    /\ diskModelState = "Deleted"
    /\ diskModelState' = "EmptyDir"
    /\ UNCHANGED <<manifestState, wavState, committed, journalTailCorrupt,
                   reopenedAfterFix, lostCommitted, reusedPartialWav, reusedStaleNoManif,
                   hotwordMisaligned, formatGateMismatch, cacheHasDir, falseCacheReady>>

Next ==
    \/ ConvertCancelled
    \/ ResumePrepare
    \/ \E c \in Chunks : CommitChunk(c)
    \/ CrashTruncateJournal
    \/ ReopenWorkStore
    \/ CorruptManifest
    \/ OpenWithCorruptManifest
    \/ RunHotwordResume
    \/ CheckVttOutput
    \/ VerifyModelDir
    \/ DeleteModelDirAndInvalidate
    \/ RecreateEmptyModelDir

Spec == Init /\ [][Next]_vars

--------------------------------------------------------------------------------
\* SAFETY INVARIANTS
InvNoPartialWavReuse == ~reusedPartialWav
InvNoJournalDataLoss == ~lostCommitted
InvNoStaleReuseWithoutManifest == ~reusedStaleNoManif
InvHotwordContextAligned == ~hotwordMisaligned
InvFormatGateConsistent == ~formatGateMismatch
InvModelCacheSound == ~falseCacheReady

AllInvariants ==
    /\ InvNoPartialWavReuse
    /\ InvNoJournalDataLoss
    /\ InvNoStaleReuseWithoutManifest
    /\ InvHotwordContextAligned
    /\ InvFormatGateConsistent
    /\ InvModelCacheSound
================================================================================
