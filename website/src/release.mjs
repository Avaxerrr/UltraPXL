export const repository = 'https://github.com/Avaxerrr/UltraPXL';

// Resolve an entire release together. Keep versioned links consistent with the sizes on the page.
export function downloads(release) {
  const tag = release.tag_name;
  if (release.draft || release.prerelease || !/^v\d+\.\d+\.\d+$/.test(tag)) {
    throw Error('Expected a stable UltraPXL release');
  }
  const asset = suffix => {
    const name = 'UltraPXL-' + tag.slice(1) + '-' + suffix;
    const file = release.assets.find(item => item.name === name);
    if (!Number.isSafeInteger(file?.size) || file.size <= 0) throw Error('Missing or empty ' + name);
    return { href: repository + '/releases/download/' + tag + '/' + name,
      size: (file.size / 1048576).toFixed(1) + ' MiB' };
  };
  return { tag, url: repository + '/releases/tag/' + tag,
    setup: asset('Setup-x64.exe'), portable: asset('Portable-x64.zip') };
}

export async function latest() {
  const headers = { Accept: 'application/vnd.github+json' };
  if (process.env.GH_TOKEN) headers.Authorization = 'Bearer ' + process.env.GH_TOKEN;
  const res = await fetch('https://api.github.com/repos/Avaxerrr/UltraPXL/releases/latest', {headers});
  if (!res.ok) throw Error('GitHub release lookup failed (' + res.status + ')');
  return downloads(await res.json());
}
