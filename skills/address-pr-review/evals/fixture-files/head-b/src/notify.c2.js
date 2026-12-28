const pendingTimers = new Map();

function scheduleNotification(fn, delayMs) {
  if (pendingTimers.has(fn)) {
    return pendingTimers.get(fn);
  }
  const handle = setTimeout(() => {
    pendingTimers.delete(fn);
    fn();
  }, delayMs);
  pendingTimers.set(fn, handle);
  return handle;
}

function debounce(fn, waitMs) {
  let timer;
  return (...args) => {
    clearTimeout(timer);
    timer = setTimeout(() => fn(...args), waitMs);
  };
}

module.exports = { scheduleNotification, debounce };
