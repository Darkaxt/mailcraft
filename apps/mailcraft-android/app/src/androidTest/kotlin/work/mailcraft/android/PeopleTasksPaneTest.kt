// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
package work.mailcraft.android

import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * (The fork: issue #124.) Verifies that People and Tasks hide their empty pane on a wide window,
 * keep the list's scroll place when the pane opens and closes, and show the Tasks notice only once.
 */
@RunWith(AndroidJUnit4::class)
class PeopleTasksPaneTest {
    @get:Rule
    val compose: ComposeTestRule = createEmptyComposeRule()

    @Test
    fun peopleListKeepsScrollWhenPaneOpensAndCloses() {
        val rows = (1..ROW_COUNT).map { PersonRow(it.toULong(), "Person %02d".format(it), "") }
        val card = PersonCard(
            id = TARGET_INDEX.toULong(),
            name = TARGET_PERSON,
            company = "Example Ltd",
            title = "",
            department = "",
            emails = emptyList(),
            phones = emptyList(),
            addresses = emptyList(),
            keptIn = "This phone",
        )
        var open by mutableStateOf<ULong?>(null)
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopStart) {
                            PeopleScreen(
                                texts = EnglishTexts,
                                data = PeopleData(
                                    query = "",
                                    state = PeopleState.Ready(PeopleList(rows, rows.size)),
                                    open = open,
                                    person = if (open != null) PersonState.Ready(card) else null,
                                ),
                                actions = PeopleActions(onOpen = { open = it }, onClose = { open = null }),
                                modifier = Modifier.requiredSize(WIDE_WIDTH, WIDE_HEIGHT),
                                hideEmptyPane = true,
                            )
                        }
                    }
                }
            }

            compose.onNodeWithText("Select a person").assertDoesNotExist()
            compose.onNode(hasScrollToNodeAction()).performScrollToNode(hasText(TARGET_PERSON))
            compose.onNodeWithText(TARGET_PERSON).assertIsDisplayed()
            compose.onNodeWithText(FIRST_PERSON).assertDoesNotExist()

            compose.onNodeWithText(TARGET_PERSON).performClick()
            compose.onNodeWithContentDescription("Back").assertExists()
            compose.onNodeWithText("Example Ltd").assertExists()
            compose.onNodeWithText(FIRST_PERSON).assertDoesNotExist()

            compose.onNodeWithContentDescription("Back").performClick()
            compose.onNodeWithContentDescription("Back").assertDoesNotExist()
            compose.onNodeWithText("Select a person").assertDoesNotExist()
            compose.onNodeWithText(TARGET_PERSON).assertIsDisplayed()
            compose.onNodeWithText(FIRST_PERSON).assertDoesNotExist()
        }
    }

    @Test
    fun tasksListKeepsScrollAndSingleNoticeWhenPaneOpensAndCloses() {
        val rows = (1..ROW_COUNT).map { TaskRow(it.toULong(), "Task %02d".format(it), null, false, false) }
        val model = TasksModel(
            today = "2026-10-14",
            groups = listOf(TaskGroup(0u, "", "This phone", rows.size, rows.size, rows)),
            places = listOf(TaskPlace(0u, "This phone")),
            offer = null,
            showCompleted = false,
        )
        var editor by mutableStateOf<DraftState?>(null)
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopStart) {
                            TasksScreen(
                                texts = EnglishTexts,
                                data = TasksData(TasksState.Ready(model), editor = editor, notice = NOTICE),
                                actions = TasksActions(
                                    onOpen = { id ->
                                        val draft = TaskDraft(
                                            id = id,
                                            title = TARGET_TASK,
                                            notes = "",
                                            due = null,
                                            important = false,
                                            account = 0u,
                                        )
                                        editor = DraftState.Ready(draft.copy(base = draft))
                                    },
                                    editor = EditorActions(onClose = { editor = null }),
                                ),
                                modifier = Modifier.requiredSize(WIDE_WIDTH, WIDE_HEIGHT),
                                hideEmptyPane = true,
                            )
                        }
                    }
                }
            }

            compose.onNodeWithText("Select a task").assertDoesNotExist()
            assertEquals(1, compose.onAllNodes(hasText(NOTICE)).fetchSemanticsNodes().size)

            compose.onNode(hasScrollToNodeAction()).performScrollToNode(hasText(TARGET_TASK))
            compose.onNodeWithText(TARGET_TASK).assertIsDisplayed()
            compose.onNodeWithText(FIRST_TASK).assertDoesNotExist()

            compose.onNodeWithText(TARGET_TASK).performClick()
            compose.onNodeWithContentDescription("Back").assertExists()
            assertEquals(0, compose.onAllNodes(hasText(NOTICE)).fetchSemanticsNodes().size)
            compose.onNodeWithText(FIRST_TASK).assertDoesNotExist()

            compose.onNodeWithContentDescription("Back").performClick()
            compose.onNodeWithContentDescription("Back").assertDoesNotExist()
            compose.onNodeWithText("Select a task").assertDoesNotExist()
            compose.onNodeWithText(TARGET_TASK).assertIsDisplayed()
            compose.onNodeWithText(FIRST_TASK).assertDoesNotExist()
        }
    }

    @Test
    fun peopleFormKeepsFocusAndCursorAcrossWidth() {
        var width by mutableStateOf(WIDE_WIDTH)
        var draft by mutableStateOf(PersonDraft())
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopStart) {
                            PeopleScreen(
                                texts = EnglishTexts,
                                data = PeopleData(
                                    query = "",
                                    state = PeopleState.Ready(PeopleList(emptyList(), 0)),
                                    editor = draft,
                                ),
                                actions = PeopleActions(form = FormActions(onDraft = { draft = it })),
                                modifier = Modifier.requiredSize(width, WIDE_HEIGHT),
                                hideEmptyPane = true,
                            )
                        }
                    }
                }
            }

            val field = hasSetTextAction() and hasText("First name")
            compose.onNode(field).performClick()
            compose.onNode(field).performTextInput(TYPED_NAME)
            assertFocusedWithCursor(TYPED_NAME)

            width = NARROW_WIDTH
            compose.waitForIdle()
            assertFocusedWithCursor(TYPED_NAME)

            width = WIDE_WIDTH
            compose.waitForIdle()
            assertFocusedWithCursor(TYPED_NAME)
        }
    }

    @Test
    fun tasksFormKeepsFocusAndCursorAcrossWidth() {
        var width by mutableStateOf(WIDE_WIDTH)
        var draft by mutableStateOf(newDraft(0u))
        val model = TasksModel(
            today = "2026-10-14",
            groups = emptyList(),
            places = listOf(TaskPlace(0u, "This phone")),
            offer = null,
            showCompleted = false,
        )
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.TopStart) {
                            TasksScreen(
                                texts = EnglishTexts,
                                data = TasksData(TasksState.Ready(model), editor = DraftState.Ready(draft)),
                                actions = TasksActions(editor = EditorActions(onDraft = { draft = it })),
                                modifier = Modifier.requiredSize(width, WIDE_HEIGHT),
                                hideEmptyPane = true,
                            )
                        }
                    }
                }
            }

            val field = hasSetTextAction() and hasText("Title")
            compose.onNode(field).performClick()
            compose.onNode(field).performTextInput(TYPED_TASK)
            assertFocusedWithCursor(TYPED_TASK)

            width = NARROW_WIDTH
            compose.waitForIdle()
            assertFocusedWithCursor(TYPED_TASK)

            width = WIDE_WIDTH
            compose.waitForIdle()
            assertFocusedWithCursor(TYPED_TASK)
        }
    }

    /** (The fork: issue #175.) System Back and the arrow ask before a changed task goes. */
    @Test
    fun backAsksBeforeAChangedTaskGoes() {
        var editor by mutableStateOf<DraftState?>(DraftState.Ready(newDraft(0u).copy(title = TYPED_TASK)))
        val guard = LeaveGuard { editor.changed() }
        val close = { guard.leave { editor = null } }
        val model = TasksModel(
            today = "2026-10-14",
            groups = emptyList(),
            places = listOf(TaskPlace(0u, "This phone")),
            offer = null,
            showCompleted = false,
        )
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                activity.setContent {
                    MaterialTheme {
                        TasksScreen(
                            texts = EnglishTexts,
                            data = TasksData(TasksState.Ready(model), editor, leaving = guard.asking),
                            actions = TasksActions(editor = EditorActions(onBack = close, onLeave = guard::answer)),
                        )
                    }
                }
            }
            compose.onNodeWithText(TYPED_TASK).assertIsDisplayed()

            scenario.onActivity { it.onBackPressedDispatcher.onBackPressed() }
            compose.onNodeWithText("Continue editing").performClick()
            compose.onNodeWithText("Unsaved Changes").assertDoesNotExist()
            compose.onNodeWithText(TYPED_TASK).assertIsDisplayed()

            compose.onNodeWithContentDescription("Back").performClick()
            compose.onNodeWithText("Discard").performClick()
            compose.onNodeWithText("Unsaved Changes").assertDoesNotExist()
            compose.onNodeWithText(TYPED_TASK).assertDoesNotExist()
        }
    }

    private fun assertFocusedWithCursor(typed: String) {
        val node = compose.onNode(hasSetTextAction() and hasText(typed))
        node.assertIsFocused()
        assertEquals(
            TextRange(typed.length),
            node.fetchSemanticsNode().config[SemanticsProperties.TextSelectionRange],
        )
    }

    private companion object {
        const val ROW_COUNT = 30
        const val TARGET_INDEX = 25
        const val FIRST_PERSON = "Person 01"
        const val TARGET_PERSON = "Person 25"
        const val FIRST_TASK = "Task 01"
        const val TARGET_TASK = "Task 25"
        const val NOTICE = "That could not be saved."
        const val TYPED_NAME = "Ada"
        const val TYPED_TASK = "Buy milk"
        val WIDE_WIDTH = 640.dp
        val NARROW_WIDTH = 400.dp
        val WIDE_HEIGHT = 500.dp
    }
}
