package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.view.KeyEvent;
import android.widget.EditText;
import android.widget.Toast;
import java.util.ArrayList;

/** Keyboard equivalents for actions on the current document page. */
final class PageActions {
  enum Action {
    COPY,
    LINKED_NOTE,
    HIGHLIGHT,
    NOTE,
    EXTEND,
    FIND
  }

  interface SelectionAction {
    void run(Action action, int start, int end, String quote);
  }

  private final Activity activity;
  private final ArrayList<String> labels = new ArrayList<>();
  private final ArrayList<Runnable> actions = new ArrayList<>();

  PageActions(Activity activity) {
    this.activity = activity;
  }

  void add(String label, Runnable action) {
    labels.add(label);
    actions.add(action);
  }

  void text(String text, SelectionAction action) {
    text(text, null, action);
  }

  void text(String text, String extend, SelectionAction action) {
    if (!text.trim().isEmpty())
      add("Select passage", () -> select(text, action, true, extend, null));
  }

  void show(String title) {
    AlertDialog.Builder dialog =
        new AlertDialog.Builder(activity).setTitle(title).setNegativeButton("Close", null);
    if (labels.isEmpty())
      dialog.setMessage("This page has no selectable text, links or illustrations.");
    else dialog.setItems(labels.toArray(new String[0]), (d, i) -> actions.get(i).run());
    dialog.show();
  }

  void select(String text, SelectionAction action, boolean annotations) {
    select(text, action, annotations, null, null);
  }

  void select(
      String text, SelectionAction action, boolean annotations, String extend, String notice) {
    AlertDialog dialog =
        new AlertDialog.Builder(activity)
            .setTitle("Select passage")
            .setPositiveButton("Copy", null)
            .setNegativeButton(annotations ? "Highlight" : "Cancel", null)
            .setNeutralButton(annotations ? "Add note" : "Copy entire range", null)
            .create();
    EditText field =
        new EditText(activity) {
          @Override
          public boolean onTextContextMenuItem(int id) {
            if (id == android.R.id.cut
                || id == android.R.id.paste
                || id == android.R.id.pasteAsPlainText) return true;
            if (id == android.R.id.copy) {
              submit(dialog, this, text, action, Action.COPY);
              return true;
            }
            return super.onTextContextMenuItem(id);
          }
        };
    field.setText(text);
    field.setFilters(
        new android.text.InputFilter[] {
          (source, start, end, dest, from, to) -> dest.subSequence(from, to)
        });
    field.setSingleLine(false);
    field.setMaxLines(12);
    field.setShowSoftInputOnFocus(false);
    field.setContentDescription("Page text. Use Shift and arrow keys to select.");
    android.widget.ScrollView scroll = new android.widget.ScrollView(activity);
    android.widget.LinearLayout fields = new android.widget.LinearLayout(activity);
    fields.setOrientation(android.widget.LinearLayout.VERTICAL);
    int pad = Math.round(20 * activity.getResources().getDisplayMetrics().density);
    fields.setPadding(pad, 0, pad, 0);
    scroll.addView(fields);
    android.widget.TextView help = new android.widget.TextView(activity);
    help.setText(
        (notice == null ? "" : notice + "\n\n")
            + (annotations
                ? "Select with Shift+arrows. Tab to an action, or use Alt+H to highlight and Alt+N"
                    + " to add a note."
                : "Select across the boundary with the handles or Shift+arrows."));
    fields.addView(help);
    fields.addView(field);
    if (annotations) {
      android.widget.LinearLayout actions = new android.widget.LinearLayout(activity);
      fields.addView(actions);
      if (extend != null)
        actionButton(actions, extend, () -> submit(dialog, field, text, action, Action.EXTEND));
      actionButton(
          actions,
          "Look up",
          () -> {
            int a = field.getSelectionStart(), b = field.getSelectionEnd();
            if (a >= 0 && b >= 0 && a != b)
              Dictionary.show(activity, text.substring(Math.min(a, b), Math.max(a, b)));
          });
      actionButton(
          fields,
          "Send to Library note…",
          () -> submit(dialog, field, text, action, Action.LINKED_NOTE));
      actionButton(actions, "Find in book", () -> submit(dialog, field, text, action, Action.FIND));
    }
    dialog.setView(scroll);
    dialog.setOnShowListener(
        d -> {
          field.requestFocus();
          field.setSelection(0);
          if (notice != null) scroll.post(() -> scroll.scrollTo(0, 0));
          dialog
              .getButton(AlertDialog.BUTTON_POSITIVE)
              .setOnClickListener(v -> submit(dialog, field, text, action, Action.COPY));
          if (annotations)
            dialog
                .getButton(AlertDialog.BUTTON_NEGATIVE)
                .setOnClickListener(v -> submit(dialog, field, text, action, Action.HIGHLIGHT));
          dialog
              .getButton(AlertDialog.BUTTON_NEUTRAL)
              .setOnClickListener(
                  v -> {
                    if (annotations) {
                      submit(dialog, field, text, action, Action.NOTE);
                    } else {
                      dialog.dismiss();
                      action.run(Action.COPY, 0, text.length(), text);
                    }
                  });
        });
    dialog.setOnKeyListener(
        (d, key, event) -> {
          Action choice;
          if (key == KeyEvent.KEYCODE_C && event.isCtrlPressed()) choice = Action.COPY;
          else if (annotations && key == KeyEvent.KEYCODE_F && event.isCtrlPressed())
            choice = Action.FIND;
          else if (annotations && key == KeyEvent.KEYCODE_H && event.isAltPressed())
            choice = Action.HIGHLIGHT;
          else if (annotations && key == KeyEvent.KEYCODE_N && event.isAltPressed())
            choice = Action.NOTE;
          else return false;
          if (event.getAction() == KeyEvent.ACTION_DOWN && event.getRepeatCount() == 0)
            submit(dialog, field, text, action, choice);
          return true;
        });
    dialog.show();
    ReadingWindow.fitDialog(activity, dialog);
  }

  private void actionButton(android.widget.LinearLayout row, String label, Runnable action) {
    android.widget.Button button = new android.widget.Button(activity);
    button.setText(label);
    button.setOnClickListener(v -> action.run());
    row.addView(button);
  }

  private void submit(
      AlertDialog dialog, EditText field, String text, SelectionAction action, Action choice) {
    int a = Math.min(field.getSelectionStart(), field.getSelectionEnd());
    int b = Math.max(field.getSelectionStart(), field.getSelectionEnd());
    if (a < 0 || b <= a || text.substring(a, b).trim().isEmpty()) {
      Toast.makeText(
              activity, "Select a passage with Shift and the arrow keys.", Toast.LENGTH_SHORT)
          .show();
      field.requestFocus();
      return;
    }
    dialog.dismiss();
    action.run(choice, a, b, text.substring(a, b));
  }
}
