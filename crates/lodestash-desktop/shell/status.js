// Places the notice the shell put in the query (landing.rs `Notice`). Text only — `textContent`,
// never markup: the message can carry a path the person chose.
const query = new URLSearchParams(location.search);
const state = query.get("state");
if (state === "starting" || state === "migrating" || state === "failed") {
  document.body.dataset.state = state;
}
for (const id of ["title", "message", "code"]) {
  const text = query.get(id);
  const el = document.getElementById(id);
  if (text && el) {
    el.textContent = text;
    el.hidden = false;
  }
}
// The shell logs the title it was given back (window.rs): how a test sees this page rendered.
document.title = query.get("title") ?? "Lodestash";
