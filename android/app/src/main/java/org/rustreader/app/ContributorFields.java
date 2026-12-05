package org.rustreader.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.text.*;
import android.view.View;
import android.widget.*;
import java.util.ArrayList;
import org.json.*;

/** Builds the optional credit rows only when the user expands them. */
final class ContributorFields {
  private static final class Person {
    final String original, role;
    String name;

    Person(String original, String role) {
      this.original = original;
      this.role = role;
      this.name = original == null ? "" : original;
    }
  }

  private final Activity activity;
  private final boolean pdf;
  private final LinearLayout rows;
  private final Button toggle;
  private final ArrayList<Person> creators, contributors;
  private boolean expanded;
  private Runnable changed = () -> {};

  ContributorFields(Activity activity, LinearLayout form, JSONObject metadata, boolean pdf) {
    this.activity = activity;
    this.pdf = pdf;
    creators = read(metadata.optJSONArray("creators"));
    contributors = read(metadata.optJSONArray("contributors"));
    toggle = new Button(activity);
    toggle.setAllCaps(false);
    form.addView(toggle);
    rows = new LinearLayout(activity);
    rows.setOrientation(LinearLayout.VERTICAL);
    form.addView(rows);
    toggle.setOnClickListener(
        v -> {
          expanded = !expanded;
          draw(null);
        });
    draw(null);
  }

  private static ArrayList<Person> read(JSONArray array) {
    ArrayList<Person> people = new ArrayList<>();
    if (array != null)
      for (int i = 0; i < array.length(); i++) {
        JSONObject credit = array.optJSONObject(i);
        if (credit != null)
          people.add(new Person(credit.optString("name"), credit.optString("role")));
      }
    return people;
  }

  void onChange(Runnable change) {
    changed = change;
  }

  private void draw(Person focus) {
    int count = creators.size() + contributors.size();
    toggle.setText("Contributors (" + count + ")");
    rows.removeAllViews();
    rows.setVisibility(expanded ? View.VISIBLE : View.GONE);
    if (!expanded) return;
    if (pdf) {
      TextView source = new TextView(activity);
      source.setText(
          "The PDF author field and XMP credits can differ. Matching author names update"
              + " together.");
      rows.addView(source);
    }
    addRows(creators, pdf ? "XMP creator" : "Additional creator", focus);
    addRows(contributors, pdf ? "XMP contributor" : "Contributor", focus);
    Button add = new Button(activity);
    add.setText("Add credit…");
    rows.addView(add);
    add.setOnClickListener(
        v -> {
          String[] choices =
              pdf
                  ? new String[] {"Creator", "Contributor"}
                  : new String[] {"Creator", "Contributor", "Editor", "Translator"};
          new AlertDialog.Builder(activity)
              .setTitle("Add credit")
              .setItems(
                  choices,
                  (d, i) -> {
                    Person added = new Person(null, i == 2 ? "edt" : i == 3 ? "trl" : "");
                    (i == 0 ? creators : contributors).add(added);
                    draw(added);
                    changed.run();
                  })
              .setNegativeButton("Cancel", null)
              .show();
        });
  }

  private void addRows(ArrayList<Person> list, String kind, Person focus) {
    int i = 0;
    for (Person person : list) {
      String role = person.role;
      if (role.equals("aut")) role = "Author";
      else if (role.equals("edt")) role = "Editor";
      else if (role.equals("trl")) role = "Translator";
      TextView label = new TextView(activity);
      label.setText(kind + " " + (++i) + (role.isEmpty() ? "" : " · " + role));
      rows.addView(label);
      LinearLayout row = new LinearLayout(activity);
      rows.addView(row);
      EditText field = new EditText(activity);
      field.setSingleLine(true);
      field.setId(View.generateViewId());
      label.setLabelFor(field.getId());
      field.setText(person.name);
      row.addView(field, new LinearLayout.LayoutParams(0, -2, 1));
      field.addTextChangedListener(
          new TextWatcher() {
            public void beforeTextChanged(CharSequence value, int start, int count, int after) {}

            public void onTextChanged(CharSequence value, int start, int before, int count) {
              person.name = value.toString();
              changed.run();
            }

            public void afterTextChanged(Editable value) {}
          });
      if (person.original == null) {
        Button remove = new Button(activity);
        remove.setText("Remove");
        row.addView(remove);
        remove.setOnClickListener(
            v -> {
              list.remove(person);
              draw(null);
              changed.run();
            });
      }
      if (focus == person) field.post(field::requestFocus);
    }
  }

  boolean changed() {
    for (Person p : creators) if (!p.name.equals(p.original)) return true;
    for (Person p : contributors) if (!p.name.equals(p.original)) return true;
    return false;
  }

  private static JSONArray encode(ArrayList<Person> people) throws JSONException {
    JSONArray array = new JSONArray();
    for (Person p : people) array.put(new JSONObject().put("name", p.name).put("role", p.role));
    return array;
  }

  String metadata(EditText[] inputs) {
    JSONArray values = new JSONArray();
    for (EditText field : inputs) values.put(field.getText().toString());
    try {
      return new JSONObject()
          .put("values", values)
          .put("creators", encode(creators))
          .put("contributors", encode(contributors))
          .toString();
    } catch (JSONException e) {
      throw new IllegalStateException(e);
    }
  }
}
