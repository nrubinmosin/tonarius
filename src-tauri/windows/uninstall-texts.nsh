; What the uninstaller's first page and its last one say (uninstall.nsh), in
; one place.

; The first page.
!define TONARIUS_ASK_TITLE "Uninstall Tonarius"
!define TONARIUS_ASK_SUBTITLE "Remove Tonarius from this PC."
!define TONARIUS_ASK_FOLDER "Tonarius will be removed from this folder:"
!define TONARIUS_ASK_ALWAYS "What Tonarius can download or make again goes with it, such as its own copies of Claude Code and Codex."
!define TONARIUS_ASK_BOX "Also delete Tonarius's settings, list of chats and logs"
!define TONARIUS_ASK_BOX_MORE "With them goes what Tonarius keeps of its agents, their messages and questions, and your answers. This cannot be undone. The chats themselves are in your accounts and stay."
!define TONARIUS_ASK_NEVER "These always stay: your accounts, your Library and its backups, projects, worktrees, temporary folders, Docker environments with their volumes, and files Tonarius does not know. The last page says where they are."

; The last page.
!define TONARIUS_STAYS_TITLE "Tonarius is uninstalled"
!define TONARIUS_STAYS_SUBTITLE "What stayed on this PC, and where."
!define TONARIUS_STAYS_NOTHING "Nothing of Tonarius's stayed."
; Where its exe could not be removed.
!define TONARIUS_UNFINISHED_TITLE "Tonarius is not uninstalled yet"
!define TONARIUS_UNFINISHED_SUBTITLE "Its program could not be removed. Close what uses it, then uninstall it again."
!define TONARIUS_STAYS_LEFT "Left in place:"
!define TONARIUS_STAYS_REMADE "What Tonarius downloaded or made itself:"
!define TONARIUS_STAYS_HELD "something of yours is in it"
!define TONARIUS_STAYS_ACCOUNTS "Your accounts:"
!define TONARIUS_STAYS_LIBRARY "Your Library, with its backups, conflicts and hooks:"
!define TONARIUS_STAYS_PROJECTS "Your projects and worktrees that you had chats in:"
!define TONARIUS_STAYS_TEMPORARY "The temporary folders of your chats, with what is in them:"
!define TONARIUS_STAYS_ENVIRONMENTS "Your Docker environments. They and their volumes are in Docker:"
!define TONARIUS_STAYS_ENVIRONMENTS_UNREAD "Their list could not be read. Docker Desktop shows them."
!define TONARIUS_STAYS_ASKED "Tonarius's settings, list of chats and logs:"
!define TONARIUS_STAYS_ASKED_ANSWERS "Tonarius's settings, list of chats and logs, and your answers to agents' questions:"
!define TONARIUS_STAYS_CALLS "Hooks of yours that call a program in Tonarius's folder. They fail where it is gone:"
!define TONARIUS_STAYS_NVIDIA "The record of Tonarius's G-SYNC profile in NVIDIA's settings:"
!define TONARIUS_STAYS_OTHER "Other files in Tonarius's folder:"
!define TONARIUS_STAYS_UNREACHABLE "cannot be reached now"
!define TONARIUS_STAYS_UNTOLD "Your accounts, Library and Docker environments:"
!define TONARIUS_STAYS_UNTOLD_MORE "Tonarius could not tell where they are. They were not touched."

; Why none of Tonarius's data was removed.
!define TONARIUS_KEPT_ALL "Tonarius's data was not removed:"
!define TONARIUS_KEPT_OTHERS "it is in a folder that could not be shown to be this Tonarius's alone."
!define TONARIUS_KEPT_MOVED "Tonarius keeps it in another folder now than when the uninstall began."
!define TONARIUS_KEPT_CORE "a Tonarius core is still running."
!define TONARIUS_KEPT_WINDOW "Tonarius may still be running, or another program has its file open."
!define TONARIUS_KEPT_UNTOLD "Tonarius could not tell for sure where your accounts, projects and Library are, and one of them may be in its folder."
