function scheduleNotification(fn, delayMs) {
  return setTimeout(fn, delayMs);
}

module.exports = { scheduleNotification };
