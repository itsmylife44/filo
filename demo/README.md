# Demo GIF

`filo.tape` records the GIF shown in the main README with
[vhs](https://github.com/charmbracelet/vhs). Record it on macOS or Linux:

```sh
brew install vhs itsmylife44/filo/filo
vhs demo/filo.tape          # run from the repo root; writes demo/filo.gif
```

The tape runs `setup.sh` off camera to create a throwaway repo at
`/tmp/billing-service`, then shows `filo init`, a few notes, a captured
failing test, and `filo handoff`.

`filo init` lists the agents it finds on the recording machine, so the output
varies a little between machines. Re-record after changing the CLI output.
