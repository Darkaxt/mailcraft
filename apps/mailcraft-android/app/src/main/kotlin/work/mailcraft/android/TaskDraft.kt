// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import androidx.compose.runtime.saveable.Saver
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.mailcraft_mobile.Core
import uniffi.mailcraft_mobile.CoreException
import uniffi.mailcraft_mobile.TaskDetail

/**
 * What the editor holds. A draft remembers [base], what the form opened with. Of a task that exists
 * ([id]) that is the task as it was read, so that saving sends only what the owner changed: a note too
 * long to be handed over whole is never written back, and what the owner did not touch stays as the
 * server has it. A new task is sent whole.
 */
internal data class TaskDraft(
    val id: ULong?,
    val title: String,
    val notes: String,
    val due: String?,
    val important: Boolean,
    val account: ULong,
    val completed: Boolean = false,
    val notesCut: Boolean = false,
    val base: TaskDraft? = null,
) {
    val canSave: Boolean get() = title.isNotBlank()

    /** The parameters of `tasks.new` or `tasks.edit`, as JSON. */
    fun params(): String {
        val fields = ArrayList<String>()
        val before = base.takeIf { id != null }
        if (id != null) fields.add("\"id\":$id") else fields.add("\"account\":$account")
        val changed = { mine: Any?, theirs: Any? -> before == null || mine != theirs }
        if (changed(title, before?.title)) fields.add("\"title\":" + jsonString(title.trim().takeScalars(MAX_TITLE)))
        if (!notesCut && changed(notes, before?.notes)) {
            fields.add("\"notes\":" + jsonString(notes.takeScalars(MAX_NOTES)))
        }
        if (changed(due, before?.due)) fields.add("\"due\":" + (due?.let(::jsonString) ?: "null"))
        if (changed(important, before?.important)) {
            fields.add("\"importance\":" + jsonString(if (important) "high" else "normal"))
        }
        return fields.joinToString(prefix = "{", postfix = "}", separator = ",")
    }

    /** True when the form shows what it opened with. */
    val unchanged: Boolean
        get() = base != null && title == base.title && notes == base.notes && due == base.due &&
            important == base.important && account == base.account
}

/**
 * The first [max] characters of this text as the core counts them (Unicode scalar values, so an
 * emoji is one and a pair of surrogates is never split).
 */
internal fun String.takeScalars(max: Int): String {
    if (max <= 0) return ""
    val end = if (codePointCount(0, length) <= max) length else offsetByCodePoints(0, max)
    return substring(0, end)
}

internal fun draftOf(detail: TaskDetail): TaskDraft {
    val task = detail.task
    val base = TaskDraft(
        id = task.id,
        title = task.title,
        notes = detail.notes,
        due = task.due,
        important = task.important,
        account = task.account,
        completed = task.completed,
        notesCut = detail.notesCut,
    )
    return base.copy(base = base)
}

internal fun newDraft(account: ULong, due: String? = null): TaskDraft {
    val base = TaskDraft(id = null, title = "", notes = "", due = due, important = false, account = account)
    return base.copy(base = base)
}

internal sealed interface DraftState {
    data object Loading : DraftState

    class Ready(val draft: TaskDraft) : DraftState

    class Failed(val message: String) : DraftState

    companion object {
        // (The fork: issue #123 — keep a half-filled task across window recreation, as PersonDraft does.)
        val Saver: Saver<DraftState?, Any> = Saver(
            save = { state ->
                val draft = (state as? Ready)?.draft
                if (draft == null) arrayListOf<String>() else packTask(draft)
            },
            restore = { saved ->
                val list = (saved as? List<*>)?.filterIsInstance<String>()
                unpackTask(list)?.let(::Ready)
            },
        )
    }
}

/** Whether the editor holds something the owner changed. */
internal fun DraftState?.changed(): Boolean = this is DraftState.Ready && !draft.unchanged

private const val TASK_FIELDS = 8

private fun packTask(draft: TaskDraft): ArrayList<String> {
    val out = ArrayList<String>(TASK_FIELDS * 2)
    addTaskFields(out, draft)
    draft.base?.let { addTaskFields(out, it) }
    return out
}

private fun addTaskFields(out: MutableList<String>, d: TaskDraft) {
    out.add(d.id?.toString().orEmpty())
    out.add(d.title)
    out.add(d.notes)
    out.add(d.due.orEmpty())
    out.add(d.important.toString())
    out.add(d.account.toString())
    out.add(d.completed.toString())
    out.add(d.notesCut.toString())
}

private fun unpackTask(list: List<String>?): TaskDraft? {
    if (list == null || (list.size != TASK_FIELDS && list.size != TASK_FIELDS * 2)) return null
    val base = if (list.size == TASK_FIELDS * 2) readTaskFields(list, TASK_FIELDS, null) else null
    return readTaskFields(list, 0, base)
}

private fun readTaskFields(s: List<String>, offset: Int, base: TaskDraft?): TaskDraft? {
    val account = s[offset + ACCOUNT_INDEX].toULongOrNull() ?: return null
    return TaskDraft(
        id = s[offset].toULongOrNull(),
        title = s[offset + 1],
        notes = s[offset + 2],
        due = s[offset + DUE_INDEX].ifEmpty { null },
        important = s[offset + IMPORTANT_INDEX].toBooleanStrictOrNull() ?: false,
        account = account,
        completed = s[offset + COMPLETED_INDEX].toBooleanStrictOrNull() ?: false,
        notesCut = s[offset + NOTES_CUT_INDEX].toBooleanStrictOrNull() ?: false,
        base = base,
    )
}

private const val DUE_INDEX = 3
private const val IMPORTANT_INDEX = 4
private const val ACCOUNT_INDEX = 5
private const val COMPLETED_INDEX = 6
private const val NOTES_CUT_INDEX = 7

internal suspend fun loadDraft(
    core: Core,
    id: ULong,
    dispatcher: CoroutineDispatcher = Dispatchers.Default,
): DraftState = withContext(dispatcher) {
    try {
        DraftState.Ready(draftOf(core.task(id)))
    } catch (_: CoreException) {
        DraftState.Failed(core.t("This task could not be read."))
    }
}

