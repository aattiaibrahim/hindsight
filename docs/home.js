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

// Download: the installer starts, and three steps say what to do with it.
(function () {
  var sheet = document.getElementById("dl-steps");
  if (!sheet || !sheet.showModal) return;
  document.addEventListener("click", function (e) {
    var a = e.target.closest && e.target.closest("[data-download]");
    // Only once site.js has pointed the button at the installer (else it opens the release page).
    if (!a || !/\.exe$/i.test(a.href)) return;
    var file = document.getElementById("dl-file");
    if (file && a.dataset.file) file.textContent = a.dataset.file;
    sheet.showModal();
  });
  // A link inside the steps closes them on the way.
  sheet.addEventListener("click", function (e) {
    if (e.target === sheet || (e.target.closest && e.target.closest('a[href^="#"]'))) sheet.close();
  });
})();

// Screenshots open full size.
(function () {
  var viewer = document.getElementById("viewer");
  if (!viewer || !viewer.showModal) return;
  var img = viewer.querySelector("img");
  document.addEventListener("click", function (e) {
    var shot = e.target.closest && e.target.closest(".shot img");
    if (!shot) return;
    img.src = shot.currentSrc || shot.src;
    img.alt = shot.alt;
    viewer.showModal();
  });
  // A click outside the picture closes it.
  viewer.addEventListener("click", function (e) {
    if (e.target === viewer || e.target === img) viewer.close();
  });
})();

// Quiet motion: sections fade up once as they scroll in (the CSS skips it with reduced motion).
(function () {
  if (!("IntersectionObserver" in window)) return;
  var items = document.querySelectorAll("main section .head, main section .shot, main section .points, main section .list, main section .flow, main section .twice, main section .table-wrap, main section .log, main section .sends, main section .faq, .specs, .last");
  var seen = new IntersectionObserver(function (entries) {
    entries.forEach(function (en) {
      if (en.isIntersecting) {
        en.target.classList.add("in");
        seen.unobserve(en.target);
      }
    });
  }, { rootMargin: "0px 0px -8% 0px", threshold: 0.08 });
  items.forEach(function (el) {
    el.classList.add("rv");
    seen.observe(el);
  });
})();

// The headline's length rolls through the lengths the app offers (Settings → Recording).
(function () {
  var roll = document.getElementById("roll");
  if (!roll) return;
  var lengths = ["15 seconds", "30 seconds", "minute", "two minutes", "three minutes", "five minutes", "ten minutes", "twenty minutes"];
  var size = roll.querySelector(".roll-size");
  var i = lengths.indexOf(size.textContent);
  var word = document.createElement("span");
  word.className = "roll-word";
  word.textContent = size.textContent;
  roll.appendChild(word);
  var fit = function () {
    roll.style.width = "";
    roll.style.width = size.getBoundingClientRect().width + "px";
  };
  fit();
  addEventListener("resize", fit);
  if (document.fonts) document.fonts.ready.then(fit);
  // Only while the headline is on screen and the tab is in front.
  var onScreen = true;
  if ("IntersectionObserver" in window) new IntersectionObserver(function (e) { onScreen = e[0].isIntersecting; }).observe(roll);
  var next = function () {
    if (document.hidden || !onScreen) return;
    i = (i + 1) % lengths.length;
    var old = word;
    old.classList.add("above");
    setTimeout(function () { old.remove(); }, 600);
    word = document.createElement("span");
    word.className = "roll-word below";
    word.textContent = lengths[i];
    roll.appendChild(word);
    size.textContent = lengths[i];
    roll.style.width = size.getBoundingClientRect().width + "px";
    // Lay it out below first (reading its size does that), then let it slide up.
    void word.offsetWidth;
    word.classList.remove("below");
  };
  setInterval(next, 2400);
})();

// Copy buttons next to commands (the Windows Security fix in the FAQ).
(function () {
  Array.prototype.forEach.call(document.querySelectorAll("[data-copy]"), function (b) {
    b.addEventListener("click", function () {
      var el = document.getElementById(b.getAttribute("data-copy"));
      if (!el || !navigator.clipboard) return;
      navigator.clipboard.writeText(el.textContent).then(function () {
        b.textContent = "Copied";
        setTimeout(function () { b.textContent = "Copy"; }, 1800);
      });
    });
  });
})();
