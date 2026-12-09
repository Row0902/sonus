import "./styles.css";
import { mount } from "svelte";
import App from "./App.svelte";
import { beginStateStream, requestCachedState } from "./state.svelte";

const target = document.getElementById("app");
if (target) {
  mount(App, { target });
  void beginStateStream().then(requestCachedState);
}
