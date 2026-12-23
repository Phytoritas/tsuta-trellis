// Runs before the first paint, so that a remembered look never flashes.
(function (root) {
  root.classList.add("js");
  try {
    var look = localStorage.getItem("look");
    if (look === "light" || look === "dark") root.dataset.look = look;
  } catch (_) {}
})(document.documentElement);
