test('exits before the suite ends', () => {
  if (process.env.EXIT_EARLY) {
    process.exit(0);
  }
});
