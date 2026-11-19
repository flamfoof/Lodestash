import "./styles/app.css";
import { mount } from "svelte";
import App from "./App.svelte";
import { ACTION_GAPS } from "./app/gaps";
import { keymap } from "./app/keymap.svelte";
import { setAppRoot } from "./app/overlay";
import { createServices } from "./app/services.svelte";
import { blockActions } from "./features/asset/actions";

const target = document.getElementById("app");
if (!target) throw new Error("#app missing from index.html");

keymap.attach(window);
setAppRoot(target);
// What this build cannot carry out is disabled, with its reason, before anything can offer it.
blockActions(ACTION_GAPS);

// The session is the server's: the window was opened at `/session?code=…`, which set the cookie
// and redirected here. The cache, the mutations and the change feed exist — and the feed is
// listening — before the first component mounts, so no read is made that the feed would not hear.
const services = createServices();

export default mount(App, { target, props: { services } });
