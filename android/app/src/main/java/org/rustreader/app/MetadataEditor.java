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
            JSONArray fields = draft.getJSONArray("values");
            String old = fields.toString();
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
                        fields,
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
      JSONArray fields,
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
    TextView preview = new TextView(activity);
    preview.setTextIsSelectable(true);
    form.addView(preview);
    Button rename = new Button(activity);
    rename.setText("Rename open file");
    if (canRename) form.addView(rename);
    AlertDialog dialog =
        new AlertDialog.Builder(activity)
            .setTitle("Edit metadata")
            .setView(scroll)
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Save edited copy…", null)
            .create();
    dialog.setOnShowListener(
        d -> {
          Button save = dialog.getButton(AlertDialog.BUTTON_POSITIVE);
          Runnable update =
              () -> {
                try {
                  String name = Native.metadataFilename(pdf, old, values(inputs));
                  preview.setText("Suggested filename\n" + name);
                  save.setEnabled(true);
                  rename.setEnabled(
                      canRename && unchanged(fields, inputs) && !name.equals(currentName));
                } catch (IOException e) {
                  preview.setText(e.getMessage());
                  save.setEnabled(false);
                  rename.setEnabled(false);
                }
              };
          for (EditText input : inputs)
            input.addTextChangedListener(
                new TextWatcher() {
                  public void beforeTextChanged(CharSequence s, int start, int count, int after) {}

                  public void onTextChanged(CharSequence s, int start, int before, int count) {
                    update.run();
                  }

                  public void afterTextChanged(Editable e) {}
                });
          update.run();
          rename.setOnClickListener(
              v -> {
                final String name;
                try {
                  name = Native.metadataFilename(pdf, old, old);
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
                String changed = values(inputs);
                try {
                  String name = Native.metadataFilename(pdf, old, changed);
                  dialog.dismiss();
                  export.extract(
                      worker,
                      name.substring(0, name.lastIndexOf('.')),
                      file -> {
                        try (ParcelFileDescriptor fd =
                            DocumentAccess.open(activity, source, false)) {
                          Native.saveEditedBook(
                              fd.getFd(), pdf, old, changed, file.getAbsolutePath());
                          return pdf ? "pdf" : "epub";
                        }
                      });
                } catch (IOException e) {
                  preview.setText(e.getMessage());
                }
              });
        });
    dialog.show();
  }

  private static boolean unchanged(JSONArray original, EditText[] inputs) {
    for (int i = 0; i < inputs.length; i++)
      if (!original.optString(i).contentEquals(inputs[i].getText())) return false;
    return true;
  }

  private static String values(EditText[] inputs) {
    JSONArray values = new JSONArray();
    for (EditText input : inputs) values.put(input.getText().toString());
    return values.toString();
  }
}
