function scheduleNotification(fn, delayMs) {
  return setTimeout(fn, delayMs);
}

function debounce(fn, waitMs) {
  let timer;
  return (...args) => {
    clearTimeout(timer);
    timer = setTimeout(() => fn(...args), waitMs);
  };
}

module.exports = { scheduleNotification, debounce };
