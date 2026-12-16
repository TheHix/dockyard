# Writing for Dockyard

Use US English in Dockyard and its repository. Keep the same names for the same things across the app, CLI, documentation, and release notes. The examples below illustrate proposed behavior for the alpha.

## Start with the reader’s question

Someone dragging photos to a server wants to know where the files will land. Someone reviewing a change to the transfer queue wants to know what happens if the connection drops. Give each reader that answer first.

For the README during development, say “Dockyard is a macOS app for transferring files over SFTP. It's still in development.” Link to installation instructions once someone has followed them on a clean Mac. Put planned features in the roadmap.

## Interface and CLI

Use sentence case. Name the action on the button. Use **Upload** for Mac to server and **Download** for server to Mac. **Transfer** covers both directions. Keep server names, paths, and file names intact. Put terminal output in a separate details view.

| Situation | Suggested copy | Action |
|---|---|---|
| First connection | Check the fingerprint for studio.example.com against the one from your provider. | Trust and continue |
| The host key changed | The key for studio.example.com changed. Dockyard stopped the connection. | View fingerprints |
| SSH worked but SFTP failed | You signed in to Studio, but the server couldn’t start SFTP. | View details |
| The server denied creation | Studio denied permission to create files in /srv/photos. | Choose another folder |
| Two known failures | 22 of 24 photos uploaded. | Retry 2 uploads |
| The final reply was lost | The connection closed before Dockyard could confirm the upload. Check the copy on Studio before trying again. | Review file |
| Another client saved a change | The file on Studio has changed since you opened it. | Compare versions |

Say what you can verify. “Your original is safe” requires evidence. If the result is unknown, avoid a success message or an automatic retry. Keep the next step visible after a toast disappears. For the CLI, keep the error code stable and put the explanation in plain language.

## Engineering documents

Explain the decision that a future maintainer might accidentally reverse. For example, “The server may have renamed the file before the connection closed. Check the destination before retrying.” A comment that simply repeats a method name adds little.

In a PR, lead with the behavior that changed. Give the shortest reproduction, the checks you ran, and any gap that affects the reviewer’s decision. A useful title might be “Keep unfinished uploads in the queue after sleep.” Skip sections that have no bearing on the change. Keep Rust lessons in the conversation with the owner unless they also explain a design choice.

For release notes, describe what someone can do or what used to go wrong. A performance claim needs a baseline, a workload, the machine, and a link to the measurement. Leave out invented quotes, personal stories, popularity claims, and unsupported comparisons.

## Editing pass

Read the text without the surrounding chat. Remove greetings, offers to help, placeholder links, generic praise, and commentary about drafting. Replace a claim like “seamlessly handles complex workflows” with the actual behavior. If a sentence sounds rehearsed, try naming the actor and the action. Keep technical terms consistent even when that means repeating a word.

Check examples against the build or label them as proposals. Verify that links support the adjacent claims. Read each button together with its message. Would someone know which file will change and what happens next?

Use [Wikipedia’s field guide to signs of AI writing](https://en.wikipedia.org/wiki/Wikipedia:Signs_of_AI_writing) for editing ideas. Its observations concern Wikipedia and do not establish authorship. Review the text in context. Automated checks can catch broken links, missing translations, and leftover placeholders. Style decisions belong in review.
