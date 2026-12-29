declare const process: { stdout: { write: (text: string) => void } };

process.stdout.write("hello from typescript\n");
