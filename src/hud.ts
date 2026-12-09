import "./styles.css";
import { mount } from "svelte";
import FloatingHudPill from "./components/FloatingHudPill.svelte";
import { beginStateStream, requestCachedState } from "./state.svelte";

const target = document.getElementById("app");
if (target) {
  mount(FloatingHudPill, { target });
  void beginStateStream().then(requestCachedState);
}
