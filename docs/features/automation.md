# Run a video preset on new files

[ReadyDrop](../../README.md) · [Guides](../README.md)

Use a disposable folder and a short test video first. Keep ReadyDrop running. This feature runs a saved **video** preset. It cannot run arbitrary commands or monitor for every kind of document.

1. Open **Video workflows** under **All Actions**. Name a preset and add compatible [video steps](video.md). Check each input and decide whether to save any intermediate output.
2. Run it manually, inspect the copy, then choose one trigger below. Confirm that there is enough space beside the source files.
3. Introduce a new clip and verify the resulting copy. Turn off the trigger before reorganizing the source folder.

| Trigger | What to expect |
| --- | --- |
| Run on new shelf videos | New videos added to that shelf are queued. Shelf delivery keeps the originating shelf's identity. |
| Watch folder | The initial contents establish a baseline. Add a new video directly to the watched directory and allow it to stabilize. Nested folders are outside the watch. |

Automatic jobs save copies beside the originals and avoid feeding their own outputs back into the queue. Use a dedicated, small directory. Scanning and waiting queues have 10,000-entry bounds. This is an in-app queue. Do not rely on replaying jobs across shutdown. Check errors and completed outputs before retrying. Folder permissions, unavailable encoders and unsupported streams can prevent processing.
