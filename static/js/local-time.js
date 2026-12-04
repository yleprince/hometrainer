// Dates are rendered in UTC by the server (it doesn't know the viewer's time zone):
// rewrite every <time datetime=… data-local> in the browser's local time.
const format = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

function localize(root = document) {
  for (const el of root.querySelectorAll("time[data-local]")) {
    const date = new Date(el.dateTime);
    if (!Number.isNaN(date.getTime())) el.textContent = format.format(date);
  }
}

localize();
document.addEventListener("htmx:afterSwap", (event) => localize(event.target));
