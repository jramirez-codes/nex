const { helper } = require("./util");

/** Shouts. */
function shout(s) {
  return s.toUpperCase() + helper();
}

module.exports = { shout };
