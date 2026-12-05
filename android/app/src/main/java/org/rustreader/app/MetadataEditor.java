package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.text.*;
import android.view.View;
import android.widget.*;
import java.io.IOException;
import java.util.concurrent.Executor;
import org.json.*;

final class MetadataEditor {
  private static final String[] LABELS = {
    "Title", "Author", "Publication date", "ISBN", "Publisher"
  };

  static void open(
      Activity activity,
      Executor worker,
      Uri source,
      boolean pdf,
      FileExport export,
      java.util.function.BiConsumer<Uri, String> renamed) {
    worker.execute(
        () -> {
          try (ParcelFileDescriptor fd = DocumentAccess.open(activity, source, false)) {
            JSONObject draft = new JSONObject(Native.editableFields(fd.getFd(), pdf));
            JSONObject metadata = draft.getJSONObject("metadata");
            String old = metadata.toString();
            boolean isbnLocked = draft.getBoolean("isbn_locked");
            boolean canRename = DocumentAccess.canRename(activity, source);
            String currentName = DocumentAccess.name(activity, source);
            String identity = DocumentAccess.positionKey(activity, source, fd);
            activity.runOnUiThread(
                () -> {
                  if (!activity.isFinishing() && !activity.isDestroyed())
                    show(
                        activity,
                        worker,
                        source,
                        pdf,
                        export,
                        old,
                        metadata,
                        isbnLocked,
                        canRename,
                        currentName,
                        identity,
                        renamed);
                });
          } catch (IOException | JSONException | SecurityException e) {
            activity.runOnUiThread(
                () -> Toast.makeText(activity, e.getMessage(), Toast.LENGTH_LONG).show());
          }
        });
  }

  private static void show(
      Activity activity,
      Executor worker,
      Uri source,
      boolean pdf,
      FileExport export,
      String old,
      JSONObject metadata,
      boolean isbnLocked,
      boolean canRename,
      String currentName,
      String identity,
      java.util.function.BiConsumer<Uri, String> renamed) {
    int pad = Math.round(20 * activity.getResources().getDisplayMetrics().density);
    ScrollView scroll = new ScrollView(activity);
    LinearLayout form = new LinearLayout(activity);
    form.setPadding(pad, pad / 2, pad, pad / 2);
    form.setOrientation(LinearLayout.VERTICAL);
    form.setFocusableInTouchMode(true);
    scroll.addView(form);
    JSONArray fields = metadata.optJSONArray("values");
    EditText[] inputs = new EditText[LABELS.length];
    for (int i = 0; i < inputs.length; i++) {
      TextView label = new TextView(activity);
      boolean locked = isbnLocked && i == 3;
      label.setText(locked ? "ISBN (package ID)" : LABELS[i]);
      form.addView(label);
      EditText field = new EditText(activity);
      field.setId(View.generateViewId());
      label.setLabelFor(field.getId());
      field.setSingleLine(true);
      if (locked) {
        field.setKeyListener(null);
        field.setTextIsSelectable(true);
      }
      field.setText(fields.optString(i));
      if (i == 2) field.setHint("YYYY, YYYY-MM or YYYY-MM-DD");
      form.addView(field);
      inputs[i] = field;
    }
    ContributorFields credits = new ContributorFields(activity, form, metadata, pdf);
    TermFields languages =
        new TermFields(form, "Languages", "Language", metadata.optJSONArray("languages"));
    TermFields subjects =
        new TermFields(form, "Subjects", "Subject", metadata.optJSONArray("subjects"));
    final String[] formats = {"Title - Author (Year)", "Author - Title (Year)", "Title (Year)"};
    android.content.SharedPreferences prefs = Positions.app(activity);
    final int[] order = {
      Math.max(0, Math.min(formats.length - 1, prefs.getInt("filename-format", 0)))
    };
    Button format = new Button(activity);
    format.setAllCaps(false);
    form.addView(format);
    CheckBox includeIsbn = new CheckBox(activity);
    includeIsbn.setText("Include ISBN when available");
    includeIsbn.setChecked(prefs.getBoolean("filename-isbn", false));
    form.addView(includeIsbn);
    TextView preview = new TextView(activity);
    preview.setTextIsSelectable(true);
    form.addView(preview);
    Button copyName = new Button(activity, null, android.R.attr.borderlessButtonStyle);
    copyName.setText("Copy filename");
    form.addView(copyName);

    Button review = new Button(activity);
    review.setText("Review changes…");
    form.addView(review);
    Button rename = new Button(activity);
    rename.setText("Rename open file");
    if (canRename) form.addView(rename);
    LinearLayout panel = new LinearLayout(activity);
    panel.setOrientation(LinearLayout.VERTICAL);
    panel.addView(scroll);
    LinearLayout progress = new LinearLayout(activity);
    progress.setPadding(pad, pad, pad, pad);
    progress.setGravity(android.view.Gravity.CENTER_VERTICAL);
    progress.addView(new ProgressBar(activity), pad * 2, pad * 2);
    TextView saving = new TextView(activity);
    saving.setPadding(pad, 0, 0, 0);
    saving.setText("Saving edited copy…");
    saving.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
    progress.addView(saving);
    panel.addView(progress);
    progress.setVisibility(View.GONE);
    AlertDialog dialog =
        new AlertDialog.Builder(activity)
            .setTitle("Edit metadata")
            .setView(panel)
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Save edited copy…", null)
            .create();
    dialog.setOnShowListener(
        d -> {
          Button save = dialog.getButton(AlertDialog.BUTTON_POSITIVE);
          Runnable update =
              () -> {
                format.setText("Filename format · " + formats[order[0]]);
                try {
                  String name =
                      Native.metadataFilename(
                          pdf,
                          old,
                          credits.metadata(inputs, subjects, languages),
                          order[0],
                          includeIsbn.isChecked());
                  preview.setText(
                      name == null
                          ? "Enter a title with filename characters to generate a name."
                          : "Suggested filename\n" + name);
                  copyName.setEnabled(name != null);
                  copyName.setOnClickListener(
                      v -> {
                        boolean copied =
                            ReadingWindow.copyText(activity, "Suggested filename", name);
                        if (!copied || android.os.Build.VERSION.SDK_INT < 33) {
                          Toast.makeText(
                                  activity,
                                  copied ? "Filename copied" : "Could not copy the filename",
                                  Toast.LENGTH_SHORT)
                              .show();
                        }
                      });

                  save.setEnabled(true);
                  boolean changed =
                      credits.changed()
                          || subjects.changed()
                          || languages.changed()
                          || !unchanged(fields, inputs);
                  review.setEnabled(changed);
                  rename.setEnabled(
                      canRename && !changed && name != null && !name.equals(currentName));
                } catch (IOException e) {
                  preview.setText(e.getMessage());
                  save.setEnabled(false);
                  copyName.setEnabled(false);
                  review.setEnabled(false);
                  rename.setEnabled(false);
                }
              };
          review.setOnClickListener(
              v -> {
                try {
                  JSONArray changes =
                      new JSONArray(
                          Native.metadataChanges(
                              pdf, old, credits.metadata(inputs, subjects, languages)));
                  showChanges(activity, changes);
                } catch (IOException | JSONException e) {
                  preview.setText(e.getMessage());
                }
              });
          format.setOnClickListener(
              v ->
                  new AlertDialog.Builder(activity)
                      .setTitle("Filename format")
                      .setSingleChoiceItems(
                          formats,
                          order[0],
                          (choice, index) -> {
                            order[0] = index;
                            prefs.edit().putInt("filename-format", index).apply();
                            choice.dismiss();
                            update.run();
                          })
                      .setNegativeButton("Cancel", null)
                      .show());
          includeIsbn.setOnCheckedChangeListener(
              (box, checked) -> {
                prefs.edit().putBoolean("filename-isbn", checked).apply();
                update.run();
              });
          credits.onChange(update);
          subjects.onChange(update);
          languages.onChange(update);
          for (EditText input : inputs) watch(input, update);
          update.run();
          rename.setOnClickListener(
              v -> {
                final String name;
                try {
                  name = Native.metadataFilename(pdf, old, old, order[0], includeIsbn.isChecked());
                  if (name == null) return;
                } catch (IOException e) {
                  preview.setText(e.getMessage());
                  return;
                }
                rename.setEnabled(false);
                save.setEnabled(false);
                worker.execute(
                    () -> {
                      try {
                        Uri updated =
                            android.provider.DocumentsContract.renameDocument(
                                activity.getContentResolver(), source, name);
                        if (updated == null)
                          throw new IOException("The document provider did not rename the file.");
                        boolean durable = DocumentAccess.retain(activity, updated);
                        String actual =
                            DocumentAccess.readableHandle(activity, updated) != null
                                ? DocumentAccess.name(activity, updated)
                                : name;
                        boolean mapped =
                            Positions.aliases(activity, updated.toString())
                                .edit()
                                .putString(updated.toString(), identity)
                                .commit();
                        boolean detached =
                            updated.equals(source)
                                || Positions.aliases(activity, source.toString())
                                    .edit()
                                    .putString(
                                        source.toString(), "reused:" + java.util.UUID.randomUUID())
                                    .commit();
                        activity.runOnUiThread(
                            () -> {
                              renamed.accept(updated, actual);
                              dialog.dismiss();
                              if (!durable) {
                                new AlertDialog.Builder(activity)
                                    .setTitle("Reopen renamed book")
                                    .setMessage(
                                        actual
                                            + "\n\n"
                                            + "Select the renamed file once to keep it available"
                                            + " after restarting RustReader.")
                                    .setPositiveButton(
                                        "Select file…",
                                        (choice, which) ->
                                            activity.startActivityForResult(
                                                DocumentAccess.picker(updated), 1))
                                    .setNegativeButton("Keep reading", null)
                                    .show();
                              } else {
                                Toast.makeText(activity, "Renamed to " + actual, Toast.LENGTH_LONG)
                                    .show();
                              }
                              if (!mapped || !detached)
                                Toast.makeText(
                                        activity,
                                        "Could not save reading state for the new filename.",
                                        Toast.LENGTH_LONG)
                                    .show();
                            });
                      } catch (IOException | RuntimeException e) {
                        activity.runOnUiThread(
                            () -> {
                              preview.setText(e.getMessage());
                              rename.setEnabled(true);
                              save.setEnabled(true);
                            });
                      }
                    });
              });
          save.setOnClickListener(
              v -> {
                String changed = credits.metadata(inputs, subjects, languages);
                try {
                  String name =
                      Native.metadataFilename(pdf, old, changed, order[0], includeIsbn.isChecked());
                  scroll.setVisibility(View.GONE);
                  progress.setVisibility(View.VISIBLE);
                  dialog.setCancelable(false);
                  save.setEnabled(false);
                  Button cancel = dialog.getButton(AlertDialog.BUTTON_NEGATIVE);
                  cancel.setEnabled(false);
                  export.editedCopy(
                      worker,
                      name == null
                          ? FileExport.name(currentName, "edited")
                          : name.substring(0, name.lastIndexOf('.')),
                      source,
                      file -> {
                        try (ParcelFileDescriptor fd =
                            DocumentAccess.open(activity, source, false)) {
                          Native.saveEditedBook(
                              fd.getFd(), pdf, old, changed, file.getAbsolutePath());
                          return pdf ? "pdf" : "epub";
                        }
                      },
                      saved -> {
                        if (saved) {
                          dialog.dismiss();
                          Toast.makeText(activity, "Saved edited copy", Toast.LENGTH_SHORT).show();
                        } else {
                          progress.setVisibility(View.GONE);
                          scroll.setVisibility(View.VISIBLE);
                          cancel.setEnabled(true);
                          dialog.setCancelable(true);
                          dialog.setCanceledOnTouchOutside(true);
                          update.run();
                        }
                      });
                } catch (IOException e) {
                  preview.setText(e.getMessage());
                }
              });
        });
    dialog.show();
    ReadingWindow.fitInputDialog(activity, dialog);
  }

  private static void showChanges(Activity activity, JSONArray changes) throws JSONException {
    ScrollView scroll = new ScrollView(activity);
    LinearLayout entries = new LinearLayout(activity);
    entries.setOrientation(LinearLayout.VERTICAL);
    int pad = Math.round(20 * activity.getResources().getDisplayMetrics().density);
    entries.setPadding(pad, 0, pad, pad / 2);
    scroll.addView(entries);
    boolean wide =
        activity.getResources().getConfiguration().screenWidthDp
                / activity.getResources().getConfiguration().fontScale
            >= 620;
    for (int i = 0; i < changes.length(); i++) {
      JSONObject row = changes.getJSONObject(i);
      TextView field = new TextView(activity);
      field.setTypeface(field.getTypeface(), android.graphics.Typeface.BOLD);
      field.setText(row.getString("field"));
      field.setPadding(0, pad / 2, 0, 0);
      entries.addView(field);
      LinearLayout values = new LinearLayout(activity);
      boolean pair = wide && !row.isNull("before") && !row.isNull("after");
      values.setOrientation(pair ? LinearLayout.HORIZONTAL : LinearLayout.VERTICAL);
      entries.addView(values);
      if (!row.isNull("before")) {
        reviewValue(
            values,
            pair,
            row.isNull("after") ? "Remove this entry" : "Before",
            row.getString("before"));
      }
      if (!row.isNull("after")) {
        reviewValue(values, pair, row.isNull("before") ? "Add" : "After", row.getString("after"));
      }
    }
    AlertDialog dialog =
        new AlertDialog.Builder(activity)
            .setTitle("Review metadata changes")
            .setView(scroll)
            .setPositiveButton("Back to editing", null)
            .show();
    ReadingWindow.fitDialog(activity, dialog);
  }

  private static void reviewValue(LinearLayout row, boolean pair, String action, String value) {
    TextView text = new TextView(row.getContext());
    SpannableString display = new SpannableString(action + " · " + value);
    display.setSpan(
        new android.text.style.StyleSpan(android.graphics.Typeface.BOLD),
        action.length() + 3,
        display.length(),
        Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
    text.setText(display);
    text.setTextIsSelectable(true);
    int gap = Math.round(6 * row.getResources().getDisplayMetrics().density);
    text.setPadding(0, gap / 2, gap, gap / 2);
    row.addView(
        text,
        pair ? new LinearLayout.LayoutParams(0, -2, 1) : new LinearLayout.LayoutParams(-1, -2));
  }

  static void watch(EditText field, Runnable update) {
    field.addTextChangedListener(
        new TextWatcher() {
          public void beforeTextChanged(CharSequence value, int start, int count, int after) {}

          public void onTextChanged(CharSequence value, int start, int before, int count) {
            update.run();
          }

          public void afterTextChanged(Editable value) {}
        });
  }

  private static boolean unchanged(JSONArray original, EditText[] inputs) {
    for (int i = 0; i < inputs.length; i++)
      if (!original.optString(i).contentEquals(inputs[i].getText())) return false;
    return true;
  }
}
