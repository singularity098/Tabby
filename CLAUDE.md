# CLAUDE.md

Notes for Claude working on Tabby. See `README.md` for what the project is.

## Git workflow

* Commit and push directly to `main`. Don't create feature branches or open pull requests unless the owner asks for one.
* Claude Code setups (the web version especially) may create their own working branch for the session. Even then, don't use that branch: commit on `main` and push `main`
(`git push origin HEAD:main`). Don't push the session branch.
* This is a solo project: branches and PRs add very little here and create unwanted overhead.

## Keeping Tabby and Chippy in step

Tabby uses code from Chippy: the `chippy-tab` and `chippy-core` crates (importing MIDI files and chiptunes, and playing a chiptune's original music), fetched by Cargo from Chippy's `main`
on GitHub and pinned in `Cargo.lock`. (Chippy likewise uses code from
Tabby.) Whenever you change code in either repository, keep both up to date
without being asked:

* Before working here, update the pin to Chippy's latest `main`
  (`cargo update -p chippy-core -p chippy-tab`), build and test, and commit the `Cargo.lock` change with
  your work (or on its own, if it is all that changed).
* After pushing a change here that Chippy uses (anything in the crates it
  depends on), update Chippy's pin to this commit too, build and test it
  there, and push it. A change to the crates both use must keep the other
  app building: fix it in the same piece of work.
* If both repositories aren't in the session, add the other one (it is
  `singularity098/Chippy` on GitHub).
