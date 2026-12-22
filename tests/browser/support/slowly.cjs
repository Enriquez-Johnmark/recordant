// Does `task` on page `p` as a computer 12 times slower would, then lets it
// go on at full speed. What waits for a frame, not for what is drawn, fails
// here: that is how focus once stayed behind after a refused form (Q7).
async function slowly(p, task) {
  const session = await p.context().newCDPSession(p);
  await session.send('Emulation.setCPUThrottlingRate', { rate: 12 });
  try { await task(); } finally { await session.send('Emulation.setCPUThrottlingRate', { rate: 1 }); await session.detach(); }
}

module.exports = { slowly };
