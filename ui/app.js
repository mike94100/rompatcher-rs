const patchInput = document.getElementById('patchFile');
const patchIndicator = document.getElementById('patchIndicator');
const lookupStatus = document.getElementById('lookupStatus');
const romInfoCard = document.getElementById('romInfoCard');
const romInfo = document.getElementById('romInfo');
const outputCard = document.getElementById('outputCard');
const romPicker = document.getElementById('romPicker');
const romSearch = document.getElementById('romSearch');
const searchModeBtn = document.getElementById('searchModeBtn');
const romPickerGroup = document.getElementById('romPickerGroup');
const archivePickerGroup = document.getElementById('archivePickerGroup');
const archivePicker = document.getElementById('archivePicker');
const outputName = document.getElementById('outputName');
const outputInfo = document.getElementById('outputInfo');
const saveOnServerCb = document.getElementById('saveOnServer');
const downloadCb = document.getElementById('downloadBtn');
const zipOutputCb = document.getElementById('zipOutput');
const actionBtn = document.getElementById('actionBtn');
const patchSpinner = document.getElementById('patchSpinner');
const patchStatus = document.getElementById('patchStatus');

let lastPatchFile = null;
let lastPatchPath = '';
let lastTargetHash = '';
let lastRomExt = '.bin';
let lastIsArchive = false;
let lastArchivePath = '';
let allRoms = [];
let searchByHash = true;
let patchRules = {};

// Load config defaults
fetch('/api/config').then(r=>r.json()).then(cfg => {
  saveOnServerCb.checked = cfg.saveonserver;
  downloadCb.checked = cfg.downloadlocal;
  zipOutputCb.checked = !!cfg.compress;
  patchRules = cfg.patch_rules || {};
}).catch(()=>{});

// Load ROMs list for manual selection fallback
fetch('/api/roms').then(r=>r.json()).then(data => {
  allRoms = data;
  populatePicker();
}).catch(()=>{});

function populatePicker(filter = '') {
  romPicker.innerHTML = '<option value="">-- Choose a ROM from your library --</option>';
  const term = filter.toLowerCase();
  allRoms
    .filter(r => {
      if (searchByHash) {
        return r.sha1.toLowerCase().includes(term) || 
               r.md5.toLowerCase().includes(term) || 
               r.crc32.toLowerCase().includes(term);
      }
      return r.path.toLowerCase().includes(term) || 
             (r.is_archive && r.archive_path.toLowerCase().includes(term));
    })
    .sort((a,b) => a.path.localeCompare(b.path))
    .forEach(r => {
      const opt = document.createElement('option');
      opt.value = r.sha1;
      opt.textContent = r.is_archive ? `${r.path} [${r.archive_path}]` : r.path;
      romPicker.appendChild(opt);
    });
}

function displayRomInfo(r) {
  lastTargetHash = r.sha1;
  lastRomExt = r.is_archive
    ? '.' + r.archive_path.split('.').pop()
    : '.' + r.path.split('.').pop();
  lastIsArchive = r.is_archive;
  lastArchivePath = r.archive_path;

  let html = '';
  if (r.is_archive) {
    html += '<div class="info-row"><span class="label">Archive Name</span><span class="val">' + r.path + '</span></div>';
    html += '<div class="info-row"><span class="label">File Name</span><span class="val">' + r.archive_path + '</span></div>';
  } else {
    html += '<div class="info-row"><span class="label">File Name</span><span class="val">' + r.path + '</span></div>';
  }
  html += '<div class="info-row"><span class="label">SHA-1</span><span class="val">' + r.sha1 + '</span></div>';
  html += '<div class="info-row"><span class="label">MD5</span><span class="val">' + r.md5 + '</span></div>';
  html += '<div class="info-row"><span class="label">CRC32</span><span class="val">' + r.crc32 + '</span></div>';
  romInfo.innerHTML = html;

  romInfoCard.style.display = 'block';
  outputCard.style.display = 'block';
  updateOutputUI();
}

function updateOutputUI() {
  const isZip = zipOutputCb.checked;
  const name = outputName.value.trim() || 'patched_rom';
  const romFilename = name + lastRomExt;

  let html = '';
  if (isZip) {
    html += '<div class="info-row"><span class="label">Archive Name</span><span class="val">' + name + '.zip</span></div>';
    html += '<div class="info-row"><span class="label">File Name</span><span class="val">' + romFilename + '</span></div>';
  } else {
    html += '<div class="info-row"><span class="label">File Name</span><span class="val">' + romFilename + '</span></div>';
  }
  outputInfo.innerHTML = html;
  updateButtonText();
}

function updateButtonText() {
  const save = saveOnServerCb.checked;
  const dl = downloadCb.checked;
  const zip = zipOutputCb.checked;
  const parts = [];
  if (save) parts.push('Save');
  if (dl) parts.push('Download');
  if (parts.length === 0) { actionBtn.disabled = true; return; }
  actionBtn.disabled = false;
  let text = parts.join(' & ') + ' ROM';
  if (zip) text += ' (Compressed)';
  actionBtn.textContent = text;
}

zipOutputCb.addEventListener('change', updateOutputUI);
saveOnServerCb.addEventListener('change', updateButtonText);
downloadCb.addEventListener('change', updateButtonText);
outputName.addEventListener('input', updateOutputUI);

function tryAutoSelectHash(val) {
  const cleanVal = val.trim().toLowerCase().startsWith('0x') ? val.trim().toLowerCase().substring(2) : val.trim().toLowerCase();
  if (cleanVal.length === 8 || cleanVal.length === 32 || cleanVal.length === 40) {
    const match = allRoms.find(r => 
      r.crc32.toLowerCase() === cleanVal || 
      r.md5.toLowerCase() === cleanVal || 
      r.sha1.toLowerCase() === cleanVal
    );
    if (match) {
      romPicker.value = match.sha1;
      displayRomInfo(match);
      return true;
    }
  }
  return false;
}

romSearch.addEventListener('input', (e) => {
  const val = e.target.value;
  populatePicker(val);
  tryAutoSelectHash(val);
});

searchModeBtn.addEventListener('click', () => {
  searchByHash = !searchByHash;
  searchModeBtn.textContent = searchByHash ? 'By Hash' : 'By Name';
  romSearch.placeholder = searchByHash ? 'Search by hash...' : 'Search ROMs...';
  populatePicker(romSearch.value);
});

romPicker.addEventListener('change', () => {
  const hash = romPicker.value;
  if (!hash) {
    outputCard.style.display = 'none';
    return;
  }
  const r = allRoms.find(rom => rom.sha1 === hash);
  if (r) displayRomInfo(r);
});

archivePicker.addEventListener('change', async () => {
  const file = patchInput.files[0];
  const internalPath = archivePicker.value;
  if (!file || !internalPath) return;

  lastPatchPath = internalPath;
  // Update output name to match the selected internal patch file
  const stem = internalPath.split('/').pop().split('\\').pop().replace(/\.[^.]+$/, '');
  outputName.value = stem;

  const form = new FormData();
  form.append('patch', file);
  form.append('patch_path', internalPath);

  try {
    const res = await fetch('/api/rom/lookup', { method: 'POST', body: form });
    const data = await res.json();

    if (!res.ok) {
      patchIndicator.innerHTML = '<span style="color:var(--red)">✗</span>';
      lookupStatus.textContent = data.error || 'lookup failed';
      lookupStatus.className = 'status error';
      return;
    }

    onLookupSuccess(data, file);
  } catch (e) {
    patchIndicator.innerHTML = '<span style="color:var(--red)">✗</span>';
    lookupStatus.textContent = 'Network error: ' + e.message;
    lookupStatus.className = 'status error';
  }
});

patchInput.addEventListener('change', async () => {
  const file = patchInput.files[0];
  if (!file) return;

  patchIndicator.textContent = '';
  lookupStatus.textContent = '';
  lookupStatus.className = 'status';
  romInfoCard.style.display = 'none';
  archivePickerGroup.style.display = 'none';
  outputCard.style.display = 'none';
  actionBtn.disabled = true;
  lastPatchFile = null;
  lastPatchPath = '';
  romPicker.value = '';
  romSearch.value = '';
  searchByHash = true;
  searchModeBtn.textContent = 'By Hash';
  romSearch.placeholder = 'Search by hash...';
  populatePicker();

  const stem = file.name.replace(/\.[^.]+$/, '');
  outputName.value = stem;

  const form = new FormData();
  form.append('patch', file);

  try {
    const res = await fetch('/api/rom/lookup', { method: 'POST', body: form });
    const data = await res.json();

    if (!res.ok) {
      patchIndicator.innerHTML = '<span style="color:var(--red)">✗</span>';
      lookupStatus.textContent = data.error || 'lookup failed';
      lookupStatus.className = 'status error';
      return;
    }

    if (data.files) {
      archivePicker.innerHTML = '<option value="">-- Select patch file --</option>';
      data.files.forEach(f => {
        const opt = document.createElement('option');
        opt.value = f;
        opt.textContent = f;
        archivePicker.appendChild(opt);
      });
      archivePickerGroup.style.display = 'block';
      patchIndicator.innerHTML = '<span style="color:var(--blue)">⋯</span>';
      lookupStatus.textContent = 'Archive detected. Please select a patch file from the list.';
      return;
    }

    onLookupSuccess(data, file);
  } catch (e) {
    patchIndicator.innerHTML = '<span style="color:var(--red)">✗</span>';
    lookupStatus.textContent = 'Network error: ' + e.message;
    lookupStatus.className = 'status error';
  }
});

function onLookupSuccess(data, file) {
  patchIndicator.innerHTML = '<span style="color:var(--green)">✓</span>';

  // Reset lookup status area; we'll rebuild it
  lookupStatus.innerHTML = '';
  lookupStatus.className = 'status';

  lastPatchFile = file;

  // Determine config-toml rule match
  let ruleMatchFound = false;
  let matchedRuleHash = '';

  if (!data.rom) {
    // Use the internal path filename if it's an archive, otherwise the uploaded file name
    const matchName = (lastPatchPath || file.name).split('/').pop().split('\\').pop();

    // Try to match based on filename rules from config
    for (const key in patchRules) {
      const rule = patchRules[key];
      // Escape regex special chars but turn * into .*
      const pattern = rule.file.replace(/[.+^${}()|[\]\\]/g, '\\$&').replace(/\*/g, '.*');
      const regex = new RegExp(`^${pattern}$`, 'i');
      
      if (regex.test(matchName)) {
        romSearch.value = rule.hash;
        populatePicker(rule.hash);
        if (tryAutoSelectHash(rule.hash)) {
          ruleMatchFound = true;
          matchedRuleHash = rule.hash;
          break;
        }
      }
    }
  }

  // Build the lookup status display: prefer config.toml over embedded CRC32
  if (ruleMatchFound) {
    const hashLen = matchedRuleHash.length;
    let hashType = '';
    if (hashLen === 8) hashType = 'CRC32';
    else if (hashLen === 32) hashType = 'MD5';
    else if (hashLen === 40) hashType = 'SHA-1';
    // Show the config.toml hash with a header
    lookupStatus.innerHTML += '<div class="info-row" style="color:var(--overlay2);font-style:italic;margin-bottom:4px">Required checksum provided via config.toml</div>';
    lookupStatus.innerHTML += '<div class="info-row"><span class="label">Required ' + hashType + '</span><span class="val">' + matchedRuleHash + '</span></div>';
    lookupStatus.className = 'status';

    // Also show embedded CRC32 if present (as secondary info)
    if (data.source_crc32) {
      lookupStatus.innerHTML += '<div class="info-row" style="color:var(--overlay2);margin-top:4px"><span class="label">Patch CRC32</span><span class="val">' + data.source_crc32 + '</span></div>';
    }
  } else if (data.source_crc32) {
    lookupStatus.innerHTML = '<div class="info-row"><span class="label">Required CRC32</span><span class="val">' + data.source_crc32 + '</span></div>';
    lookupStatus.className = 'status';
  }

  if (data.rom) {
    romPickerGroup.style.display = 'none';
    displayRomInfo(data.rom);
  } else {
    romPickerGroup.style.display = 'block';
    romInfoCard.style.display = 'block';
    if (!ruleMatchFound && !data.source_crc32) {
      romInfo.innerHTML = '';
      outputCard.style.display = 'none';
      lookupStatus.innerHTML = '<div class="info-row" style="color:var(--overlay2)">IPS & XDelta patches do not specify a target ROM.<br>Select one manually or configure a default ROM in the config file.</div>';
      lookupStatus.className = 'status';
    } else if (!ruleMatchFound) {
      // data.source_crc32 is set but no ROM match — show the "no match" message
      romInfo.innerHTML = '';
      outputCard.style.display = 'none';
      lookupStatus.innerHTML += '<div class="info-row" style="color:var(--overlay2);margin-top:8px">No match found in library. Select a ROM manually to proceed.</div>';
    }
  }
}

actionBtn.addEventListener('click', async () => {
  if (!lastPatchFile || !lastTargetHash) return;

  const save = saveOnServerCb.checked;
  const dl = downloadCb.checked;
  if (!save && !dl) return;

  actionBtn.disabled = true;
  patchSpinner.classList.add('active');
  patchStatus.textContent = '';
  patchStatus.className = 'status';

  const form = new FormData();
  form.append('patch', lastPatchFile);
  form.append('target_hash', lastTargetHash);
  if (lastPatchPath) {
    form.append('patch_path', lastPatchPath);
  }
  if (zipOutputCb.checked) {
    form.append('compress', 'zip');
  }
  form.append('save_on_server', save ? 'true' : 'false');

  const nameVal = outputName.value.trim();
  if (nameVal) {
    form.append('output_name', nameVal);
  }

  try {
    const res = await fetch('/api/patch', { method: 'POST', body: form });

    if (!res.ok) {
      const errData = await res.json().catch(() => ({ error: res.statusText }));
      patchStatus.textContent = 'Patch failed: ' + (errData.error || 'unknown error');
      patchStatus.className = 'status error';
      actionBtn.disabled = false;
      patchSpinner.classList.remove('active');
      return;
    }

    const cd = res.headers.get('Content-Disposition') || '';
    const match = cd.match(/filename="?(.+?)"?$/);
    const filename = match ? match[1] : 'patched_rom' + lastRomExt;

    const msgs = [];
    if (save) msgs.push('saved alongside base ROM');
    if (dl) {
      const blob = await res.blob();
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = filename;
      a.click();
      msgs.push('download started');
    }

    patchStatus.textContent = 'Patch successful — ' + msgs.join(', ');
    patchStatus.className = 'status success';
    actionBtn.disabled = false;
    patchSpinner.classList.remove('active');
  } catch (e) {
    patchStatus.textContent = 'Network error: ' + e.message;
    patchStatus.className = 'status error';
    actionBtn.disabled = false;
    patchSpinner.classList.remove('active');
  }
});