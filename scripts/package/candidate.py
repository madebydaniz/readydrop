"""Read-only admission, same-attempt validation barrier and final key release."""
import base64
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess as sp
import sys
import tempfile
import time
from urllib.request import Request, urlopen

REPO = 'madebydaniz/readydrop'
OWNER = 12957595
REPO_ID = 1494540011
PIN = 'feb01a30bc719278424ac1a3e9ffc0271ca9222e04d59caee076895465562ca7'
RUNNERS = {'linux-x64': 'ubuntu-24.04', 'linux-arm64': 'ubuntu-24.04-arm',
           'macos-arm64': 'macos-latest', 'windows-x64': 'windows-latest'}
ENV = os.environ


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def api(path):
    req = Request('https://api.github.com/repos/' + REPO + '/' + path,
                  headers={'Authorization': 'Bearer ' + ENV['GH_TOKEN']})
    with urlopen(req, timeout=30) as resp:
        return json.load(resp)


def targets(scope):
    require(scope in ('linux', 'full'), 'Unknown validation policy')
    return [t for t in RUNNERS if scope == 'full' or t.startswith('linux-')]


def recipient(value):
    require(value and hashlib.sha256(value.encode()).hexdigest() == PIN,
            'Missing or unapproved public recipient')
    sp.run(['age', '-r', value], input=b'ReadyDrop', stdout=sp.DEVNULL, check=True)


def event_scope(event, sha):
    require(re.fullmatch('[a-f0-9]{40}', sha) and event['after'] == sha and
            event['created'] and not event['forced'] and not event['deleted'] and
            event['before'] == '0' * 40 and event['repository']['id'] == REPO_ID and
            event['repository']['full_name'] == REPO and event['sender']['id'] == OWNER,
            'Expected an owner-created source ref')
    match = re.fullmatch('refs/heads/qa/(linux|full)/' + sha + r'(?:-[1-9][0-9]{0,3})?', event['ref'])
    require(match, 'Expected a single-use ref named for this exact commit')
    return match[1]


def completed(jobs, required, sha, run):
    found = {job['name'] for job in jobs}
    require(len(jobs) == len(found) and found == set(required), 'Unexpected or missing jobs')
    for job in jobs:
        require(job['head_sha'] == sha and job['run_id'] == run and
                job['status'] == 'completed' and job['conclusion'] == 'success',
                'Unsuccessful or unrelated job ' + job['name'])


def source(sha):
    head = api('commits/develop')
    require(head['sha'] == sha and head['commit']['verification']['verified'],
            'Expected a verified develop head')
    prs = api('commits/' + sha + '/pulls')
    require(any(p['merge_commit_sha'] == sha and p['merged_at'] and
                p['base']['ref'] == 'develop' for p in prs), 'Require a merged PR')
    runs = api('actions/workflows/ci.yml/runs?event=push&branch=develop&head_sha=' + sha)
    ci = runs['workflow_runs'][0]
    require(ci['head_sha'] == sha and ci['conclusion'] == 'success', 'Missing green source CI')
    data = api(f"actions/runs/{ci['id']}/jobs?per_page=100")
    require(len(data['jobs']) == data['total_count'], 'Incomplete source job list')
    completed(data['jobs'], ['advisories'] + [f'check ({os_name})' for os_name in RUNNERS.values()],
              sha, ci['id'])
    print('Approved source', sha, 'CI', ci['id'])


def output(name, value):
    with open(ENV['GITHUB_OUTPUT'], 'a', encoding='utf-8') as out:
        print(f'{name}={value}', file=out)


def preflight(scope, sha):
    source(sha)
    public = ENV['RECIPIENT']
    recipient(public)
    sp.run(['cargo', 'metadata', '--locked', '--no-deps', '--format-version', '1'],
           stdout=sp.DEVNULL, check=True)
    # The runners only receive the public transport key. Hold the sealed identity
    # as a job output until all four jobs (or both Linux jobs) have succeeded.
    with tempfile.TemporaryDirectory() as tmp:
        key = Path(tmp) / 'transport'
        sp.run(['age-keygen', '-o', key], check=True, stderr=sp.DEVNULL)
        transport = sp.check_output(['age-keygen', '-y', key], text=True).strip()
        sealed = sp.check_output(['age', '-r', public, key])
    output('transport', transport)
    output('sealed', base64.b64encode(sealed).decode())
    output('scope', scope)
    output('matrix', json.dumps({'include': [dict(target=t, os=RUNNERS[t]) for t in targets(scope)]}))


def jobs_for(run, attempt):
    data = api(f'actions/runs/{run}/attempts/{attempt}/jobs?per_page=100')
    require(len(data['jobs']) == data['total_count'], 'Incomplete job list')
    return data['jobs']


def required(scope):
    return ['Admission'] + [prefix + t for t in targets(scope) for prefix in ('Helpers ', 'Validate ')]


def validated(jobs, scope, sha, run):
    seen = set()
    for j in jobs:
        if j['name'] == 'Delivery':
            continue
        require(j['run_id'] == run and j['head_sha'] == sha and j['name'] not in seen,
                'Wrong run, source or repeated job')
        seen.add(j['name'])
        require(j['conclusion'] in (None, 'success'), 'Validation failed')
        if j['name'].startswith('Validate '):
            steps = {s['name']: s['conclusion'] for s in j['steps']}
            for key in ('Integrity', 'Installation', 'Upgrade and launch', 'Runtime verified'):
                require(steps.get(key) in ('success', None), 'Required validation step did not pass')
                if steps.get(key) != 'success':
                    return False
        elif j['conclusion'] != 'success':
            return False
    return seen == set(required(scope))


def main():
    sha = ENV['GITHUB_SHA']
    run, attempt = int(ENV['GITHUB_RUN_ID']), int(ENV['GITHUB_RUN_ATTEMPT'])
    event = json.loads(Path(ENV['GITHUB_EVENT_PATH']).read_bytes())
    scope = event_scope(event, sha)
    require(ENV['GITHUB_EVENT_NAME'] == 'push' and ENV['GITHUB_ACTOR_ID'] == str(OWNER)
            and ENV['GITHUB_TRIGGERING_ACTOR'] == 'madebydaniz' and attempt == 1
            and ENV.get('RUNNER_DEBUG') != '1', 'Untrusted invocation')
    action, = sys.argv[1:]
    if action == 'preflight':
        preflight(scope, sha)
    elif action == 'barrier':
        for _ in range(240):
            if validated(jobs_for(run, attempt), scope, sha, run):
                return
            time.sleep(20)
        raise TimeoutError('Other validation jobs have not passed')
    elif action == 'approve':
        jobs = [j for j in jobs_for(run, attempt) if j['name'] != 'Delivery']
        completed(jobs, required(scope), sha, run)
        require(validated(jobs, scope, sha, run), 'Incomplete validations')
        source(sha)
        data = api(f'actions/runs/{run}/artifacts?per_page=100')
        entries = data['artifacts']
        require(len(entries) == data['total_count'], 'Incomplete artifact list')
        expected = {f'sealed-{t}-{run}' for t in targets(scope)}
        require(len(entries) == len(expected) and {a['name'] for a in entries} == expected,
                'Missing or unexpected transport')
        for item in entries:
            require(item['workflow_run']['id'] == run and item['workflow_run']['head_sha'] == sha,
                    'Transport belongs to another run or revision')
            require(not item['expired'] and re.fullmatch('sha256:[0-9a-f]{64}', item['digest']),
                    'Missing artifact integrity metadata')
            print(item['name'], item['id'], item['digest'])
    else:
        raise ValueError('Invalid operation')


if __name__ == '__main__':
    main()
