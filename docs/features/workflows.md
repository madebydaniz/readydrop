# Repeat a series of actions

[ReadyDrop](../../README.md) · [Guides](../README.md)

Use a Quick Action for one operation. Open **All Actions → Workflows** to build a sequence. Check which tools and input types the editor actually offers. Video has its own workflow controls.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/workflow.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/workflow.webp"><img src="../screenshots/en/light/workflow.webp" width="516" alt="Available media and PDF tools in Workflows"></picture></p>

## Build a five-page packet

1. Collect two photographs and a three-page PDF. Add **Images to PDF**, choose just the two photographs and check their order.
2. Add **Make PDF Searchable**. Under **Choose inputs**, pick the PDF produced in step one. Choose the languages on the photographed pages.
3. Add **Merge PDFs**. Choose the searchable result followed by the original three-page PDF. Avoid including the unprocessed intermediate a second time.
4. Name the output, review the destination and run. Check for five pages, open the last page and search one of the first two. Keep an intermediate only if you also need it separately.

Each step can use its own subset of compatible shelf items and earlier outputs. Check connections after changing a tool. An unavailable or failed input can block dependent steps.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/editor.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/editor.webp"><img src="../screenshots/en/light/editor.webp" width="516" alt="Workflow editor with resize settings, source dimensions and the destination folder"></picture></p>

## Reuse the editable copy

Add [PDF to Word](pdf.md#edit-a-pdf-in-word) and select the source PDFs and their recognition languages. Add **Convert to Markdown** and choose the Word step's output under **Choose inputs**. Keep intermediate results if you need both DOCX and Markdown. Check the Word text before relying on either copy. A recognition error can carry through both steps.

## Save and run again

Use **Save flow** to name a recipe. Reopen it to edit steps. On another shelf review the new bindings. Compatible files may be selected again, so reselect custom subsets. The app can reuse step settings as app or shelf defaults. A run choice wins over an individual shelf default, then the app default. Check input names and destinations each time.

## Delivery and recovery

- Quick Actions can show results in this shelf or a new one without asking for a folder. A file manager destination exposes **Save in**. Workflow output controls can also specify a folder. Use a durable folder for files you must keep.
- Replacing items on a shelf changes its references. Separately, turning off **Make a copy** where offered can write back to an external source. Keep copies enabled. A managed clipboard input gets a separate output.
- Check progress and the list of outputs and errors. Cancel stops remaining work where possible. Already published files remain. Retry a failed item after fixing the cause. Successful outputs are retained within that run. Re-running a recipe is a new job.
- An output can still contain identifying information. Check [metadata](images.md#remove-image-metadata), [redaction](../shared/smart-redaction.md) and [archive settings](archives.md) before sending it.
