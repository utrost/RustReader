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

  static void open(Activity activity, Executor worker, Uri source, boolean pdf, FileExport export) {
    worker.execute(
        () -> {
          try (ParcelFileDescriptor fd = DocumentAccess.open(activity, source, false)) {
            String old = Native.editableFields(fd.getFd(), pdf);
            JSONArray fields = new JSONArray(old);
            activity.runOnUiThread(
                () -> {
                  if (!activity.isFinishing() && !activity.isDestroyed())
                    show(activity, worker, source, pdf, export, old, fields);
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
      JSONArray fields) {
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
      label.setText(LABELS[i]);
      form.addView(label);
      EditText field = new EditText(activity);
      field.setId(View.generateViewId());
      label.setLabelFor(field.getId());
      field.setSingleLine(true);
      field.setText(fields.optString(i));
      if (i == 2) field.setHint("YYYY, YYYY-MM or YYYY-MM-DD");
      form.addView(field);
      inputs[i] = field;
    }
    TextView preview = new TextView(activity);
    preview.setTextIsSelectable(true);
    form.addView(preview);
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
                } catch (IOException e) {
                  preview.setText(e.getMessage());
                  save.setEnabled(false);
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

  private static String values(EditText[] inputs) {
    JSONArray values = new JSONArray();
    for (EditText input : inputs) values.put(input.getText().toString());
    return values.toString();
  }
}
