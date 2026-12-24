"use strict";
const launcherApi = window.acpcLauncher;
function applyLauncherStrings(strings) {
    document.title = strings.windowTitle;
    for (const element of document.querySelectorAll('[data-copy]')) {
        const value = strings[element.getAttribute('data-copy') ?? ''];
        if (typeof value === 'string')
            element.textContent = value;
    }
    for (const element of document.querySelectorAll('[data-copy-placeholder]')) {
        const value = strings[element.getAttribute('data-copy-placeholder') ?? ''];
        if (typeof value === 'string')
            element.setAttribute('placeholder', value);
    }
}
function bindRemoteForm(strings) {
    const remoteForm = document.querySelector('#remote-form');
    const remoteInput = remoteForm?.querySelector('input');
    const remoteButton = remoteForm?.querySelector('button');
    const remoteStatus = remoteForm?.querySelector('[role="status"]');
    if (!remoteForm || !remoteInput || !remoteButton || !remoteStatus)
        return;
    remoteForm.addEventListener('submit', (event) => {
        event.preventDefault();
        void (async () => {
            remoteButton.disabled = true;
            remoteStatus.textContent = '';
            try {
                remoteStatus.textContent = (await launcherApi.openHosted(remoteInput.value)) ?? '';
            }
            catch {
                remoteStatus.textContent = strings.openServerFailed;
            }
            finally {
                remoteButton.disabled = false;
            }
        })();
    });
}
function bindLocalPathChooser(strings, localStatus, key) {
    const button = document.querySelector(`#local-path-${key}`);
    const value = document.querySelector(`#local-path-${key}-value`);
    if (button === null || value === null || localStatus === null)
        return;
    button.addEventListener('click', () => {
        void (async () => {
            button.disabled = true;
            try {
                const chosen = await launcherApi.chooseLocal(key);
                if (chosen !== null)
                    value.textContent = chosen;
            }
            catch {
                localStatus.textContent = strings.chooserFailed;
            }
            finally {
                button.disabled = false;
            }
        })();
    });
}
function bindOpenLocalButton(strings, localStatus) {
    const openLocalButton = document.querySelector('#open-local');
    if (openLocalButton === null || localStatus === null)
        return;
    openLocalButton.addEventListener('click', () => {
        void (async () => {
            openLocalButton.disabled = true;
            localStatus.textContent = '';
            try {
                localStatus.textContent = (await launcherApi.openLocal()) ?? '';
            }
            catch {
                localStatus.textContent = strings.openLocalFailed;
            }
            finally {
                openLocalButton.disabled = false;
            }
        })();
    });
}
void launcherApi.getStrings().then((strings) => {
    if (strings === null)
        return;
    applyLauncherStrings(strings);
    bindRemoteForm(strings);
    const localStatus = document.querySelector('#local-status');
    bindLocalPathChooser(strings, localStatus, 'data');
    bindLocalPathChooser(strings, localStatus, 'workspace');
    bindOpenLocalButton(strings, localStatus);
});
