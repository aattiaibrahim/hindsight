// The home page's small bits: the Alt+F10 demo and the screenshot switcher.
(function () {
  // Alt+F10 on the page (or a click on the keys) "saves a clip".
  var toast = document.getElementById("toast");
  var timer;
  var save = function () {
    if (!toast) return;
    toast.classList.add("on");
    clearTimeout(timer);
    timer = setTimeout(function () { toast.classList.remove("on"); }, 2600);
  };
  addEventListener("keydown", function (e) {
    if (e.altKey && e.key === "F10") { e.preventDefault(); save(); }
  });
  var tryKeys = document.getElementById("try");
  if (tryKeys) tryKeys.addEventListener("click", save);

  // Screenshot tabs, with arrow keys between them.
  var picker = document.getElementById("picker");
  if (!picker) return;
  var tabs = Array.prototype.slice.call(picker.querySelectorAll('[role="tab"]'));
  var pick = function (tab, focus) {
    tabs.forEach(function (t) {
      var on = t === tab;
      t.setAttribute("aria-selected", String(on));
      t.tabIndex = on ? 0 : -1;
      var panel = document.getElementById(t.getAttribute("aria-controls"));
      if (panel) panel.hidden = !on;
      var video = panel && panel.querySelector("video");
      if (video && !on) video.pause();
      if (video && on && !matchMedia("(prefers-reduced-motion: reduce)").matches) video.play().catch(function () {});
    });
    if (focus) tab.focus();
  };
  picker.addEventListener("click", function (e) {
    var tab = e.target.closest('[role="tab"]');
    if (tab) pick(tab);
  });
  picker.addEventListener("keydown", function (e) {
    var i = tabs.indexOf(document.activeElement);
    if (i < 0) return;
    var next = e.key === "ArrowRight" ? i + 1 : e.key === "ArrowLeft" ? i - 1 : e.key === "Home" ? 0 : e.key === "End" ? tabs.length - 1 : null;
    if (next === null) return;
    e.preventDefault();
    pick(tabs[(next + tabs.length) % tabs.length], true);
  });
  // Reduced motion: the demo video waits for a click on play.
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
    var v = document.querySelector("#v-trim video");
    if (v) { v.removeAttribute("autoplay"); v.pause(); v.controls = true; }
  }
})();

// A link to a question (like "Windows blocked it?") opens its answer.
(function () {
  var open = function () {
    var el = location.hash && document.getElementById(location.hash.slice(1));
    if (el && el.tagName === "DETAILS") el.open = true;
  };
  addEventListener("hashchange", open);
  open();
})();
