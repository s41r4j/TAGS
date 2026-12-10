// Applies the saved theme before first paint so the page never flashes the wrong colours.
try {
  document.documentElement.dataset.theme = localStorage.getItem("tagsTheme") || "graphite";
} catch {
  document.documentElement.dataset.theme = "graphite";
}
