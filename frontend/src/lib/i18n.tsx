import React, {
  createContext,
  useContext,
  useState,
  useEffect,
  useCallback,
  type ReactNode,
} from "react";

export type Locale = "id" | "en";

export interface Translations {
  common: {
    save: string;
    cancel: string;
    loading: string;
    error: string;
    success: string;
    retry: string;
    delete: string;
    close: string;
    back: string;
    or: string;
    active: string;
    guest: string;
    processing: string;
  };
  landing: {
    brandName: string;
    brandAria: string;
    navAria: string;
    mobileNavAria: string;
    openNavAria: string;
    navFeatures: string;
    navHowItWorks: string;
    navFaq: string;
    hello: string;
    signIn: string;
    openWorkspace: string;
    startClipping: string;
    languageLabel: string;
    heroEyebrow: string;
    heroTitlePrefix: string;
    heroTitleHighlight: string;
    heroTitleSuffix: string;
    heroLede: string;
    heroWatch: string;
    heroNote: string;
    heroVisualAria: string;
    heroScreenshotAlt: string;
    proofLabel: string;
    proofTags: [string, string, string, string];
    featuresEyebrow: string;
    featuresTitlePrefix: string;
    featuresTitleHighlight: string;
    featuresLede: string;
    featuresCards: [
      { title: string; desc: string },
      { title: string; desc: string },
      { title: string; desc: string },
      { title: string; desc: string },
    ];
    transformEyebrow: string;
    transformTitlePrefix: string;
    transformTitleHighlight: string;
    transformLede: string;
    transformSourceLabel: string;
    transformSourceDesc: string;
    transformArrowLine1: string;
    transformArrowLine2: string;
    transformOutputsLabel: string;
    transformOutputs: [string, string, string];
    transformOutputsDesc: string;
    stepsEyebrow: string;
    stepsTitlePrefix: string;
    stepsTitleHighlight: string;
    stepsItems: [
      { title: string; desc: string },
      { title: string; desc: string },
      { title: string; desc: string },
    ];
    productEyebrow: string;
    productTitlePrefix: string;
    productTitleHighlight: string;
    productLede: string;
    productBullets: [string, string, string];
    productImgAlt: string;
    faqEyebrow: string;
    faqTitlePrefix: string;
    faqTitleHighlight: string;
    faqItems: Array<{ q: string; a: string }>;
    finalEyebrow: string;
    finalTitlePrefix: string;
    finalTitleHighlight: string;
    finalLede: string;
    footerTagline: string;
    footerWorkspace: string;
    footerOpenApp: string;
    footerCopyright: string;
  };
  auth: {
    welcomeTitle: string;
    welcomeBackTitle: string;
    registerDesc: string;
    signinDesc: string;
    signInTab: string;
    createAccountTab: string;
    closeModal: string;
    uniqueHandle: string;
    emailPlaceholder: string;
    emailOrUserPlaceholder: string;
    togglePassword: string;
    passwordMinHint: string;
    passwordEnterHint: string;
    agreePrefix: string;
    termsOfService: string;
    and: string;
    privacyPolicy: string;
    createFreeAccount: string;
    signInBtn: string;
    processingBtn: string;
    alreadyHaveAccount: string;
    newToStudio: string;
    signInLink: string;
    createAccountLink: string;
    securityBadge: string;
    errUsernameRequired: string;
    errUsernameMin: string;
    errAgreeTerms: string;
    errPasswordMin: string;
    errAuth: string;
    toastAccountCreated: string;
    toastWelcomeStudio: string;
    toastSignedIn: string;
    toastWelcomeBack: string;
  };
  header: {
    studio: string;
    pipelineSubtitle: string;
    exportPresets: string;
    personalWorkspace: string;
    notifications: string;
    appearance: string;
    switchLang: string;
    currentLang: string;
    projects: string;
    newProject: string;
    settings: string;
    back: string;
    signIn: string;
  };
  sidebar: {
    studio: string;
    clips: string;
    recents: string;
    noProjects: string;
    uploadToStart: string;
    settings: string;
    signOut: string;
    signIn: string;
    readyCount: string;
    failed: string;
    queued: string;
    untitledVideo: string;
    openMenu: string;
    closeMenu: string;
    projects: string;
    newClip: string;
    guestTitle: string;
    guestDesc: string;
  };
  gallery: {
    pageTitle: string;
    pageSubtitle: string;
    projectCount: string;
    quickTitle: string;
    quickSubtitle: string;
    sourceLabel: string;
    urlPlaceholder: string;
    dropPrompt: string;
    dropActive: string;
    browse: string;
    removeSource: string;
    queryLabel: string;
    queryPlaceholder: string;
    goToStudio: string;
    process: string;
    processing: string;
    processHint: string;
    sourceRequired: string;
    invalidUrl: string;
    unsupportedFile: string;
    processStarted: string;
    libraryLabel: string;
    searchPlaceholder: string;
    searchLabel: string;
    time: Record<"all" | "today" | "yesterday" | "week" | "month" | "older", string>;
    status: Record<"all" | "ready" | "processing" | "failed" | "pinned", string>;
    state: Record<"ready" | "processing" | "queued" | "failed", string>;
    pinnedGroup: string;
    sourceFilter: string;
    sourceAll: string;
    sourceUpload: string;
    sourceUrl: string;
    aspectFilter: string;
    aspectAll: string;
    agentFilter: string;
    agentAll: string;
    sortLabel: string;
    sort: Record<"updated" | "newest" | "name" | "clips" | "score", string>;
    viewGrid: string;
    viewList: string;
    clipCount: string;
    clipCountOne: string;
    topScore: string;
    noClipsYet: string;
    menuLabel: string;
    openProject: string;
    pin: string;
    unpin: string;
    retry: string;
    downloadAll: string;
    openFolder: string;
    stop: string;
    delete: string;
    deleteTitle: string;
    deleteDesc: string;
    deleteConfirm: string;
    deleted: string;
    retryStarted: string;
    stopped: string;
    exportDone: string;
    emptyTitle: string;
    emptyDesc: string;
    emptySteps: [string, string, string];
    checkAgents: string;
    openStudio: string;
    filteredTitle: string;
    filteredTitleNoQuery: string;
    filteredDesc: string;
    clearFilters: string;
    loading: string;
    untitled: string;
    progressLabel: string;
  };
  project: {
    backToProjects: string;
    notFoundTitle: string;
    notFoundDesc: string;
    openFolder: string;
    stop: string;
    transcriptTab: string;
    transcriptPending: string;
    transcriptNone: string;
    transcriptMeta: string;
    transcriptCopy: string;
    transcriptCopied: string;
    transcriptLoadFailed: string;
    transcriptInClip: string;
  };
  desktop: {
    pageTitle: string;
    pageSubtitle: string;
    agentsTitle: string;
    agentsDesc: string;
    rescan: string;
    scanning: string;
    lastScan: string;
    statusReady: string;
    statusReadyGui: string;
    statusNeedsLogin: string;
    statusGuiOnly: string;
    statusNotInstalled: string;
    setDefault: string;
    isDefault: string;
    model: string;
    customModel: string;
    customModelPlaceholder: string;
    video: string;
    transcriptOnly: string;
    unverified: string;
    unverifiedHint: string;
    version: string;
    agentHintInstall: string;
    agentHintLogin: string;
    agentHintGui: string;
    mcpTitle: string;
    mcpDesc: string;
    connect: string;
    disconnect: string;
    connected: string;
    notDetected: string;
    connectedToast: string;
    disconnectedToast: string;
    mcpManual: string;
    mcpManualHint: string;
    mcpCopy: string;
    mcpCopied: string;
    mcpUpdate: string;
    mcpStale: string;
    mcpLastUsed: string;
    mcpNotUsed: string;
    mcpClientsTitle: string;
    updatedToast: string;
    mcpAgentOption: string;
    doctorTitle: string;
    doctorDesc: string;
    runDoctor: string;
    checking: string;
    checkOk: string;
    checkWarning: string;
    checkMissing: string;
    checkError: string;
    required: string;
    optional: string;
    disk: string;
    dataDir: string;
    secretBackend: string;
    secretKeychain: string;
    secretFile: string;
    accountTitle: string;
    accountDesc: string;
    signedInAs: string;
    notSignedIn: string;
    processingTitle: string;
    analysisMode: string;
    analysisVideo: string;
    analysisKeyframes: string;
    whisperModel: string;
    whisperModelLabels: Record<string, string>;
    whisperLanguage: string;
    subtitleLanguage: string;
    subtitleLanguageSame: string;
    subtitleLanguageHint: string;
    languageAuto: string;
    languageAutoHint: string;
    aiTimeout: string;
    maxJobs: string;
    maxRenders: string;
    restartHint: string;
    ytCookies: string;
    ytCookiesOff: string;
    ytCookiesHint: string;
    advancedTitle: string;
    promptPack: string;
    promptPackDesc: string;
    telemetry: string;
    telemetryDesc: string;
    saved: string;
    loadFailed: string;
    agentLabel: string;
    noAgent: string;
    manageAgents: string;
  };
  publishing: {
    title: string;
    desc: string;
    bufferTitle: string;
    noAccounts: string;
    accountLabel: string;
    apiKey: string;
    apiKeyHint: string;
    addAccount: string;
    checkingKey: string;
    accountAdded: string;
    removeAccount: string;
    removeAccountTitle: string;
    removeAccountDesc: string;
    hostTitle: string;
    hostActive: string;
    hostNone: string;
    provider: string;
    secretKept: string;
    publicUrl: string;
    publicUrlHint: string;
    saveHost: string;
    testHost: string;
    removeHost: string;
    hostSaved: string;
    hostRemoved: string;
    dialogTitle: string;
    dialogDesc: string;
    loadingChannels: string;
    noChannels: string;
    noHost: string;
    openSettings: string;
    channels: string;
    disconnected: string;
    noVideo: string;
    text: string;
    when: string;
    modeQueue: string;
    modeNext: string;
    modeNow: string;
    modeCustom: string;
    dueAt: string;
    dueInvalid: string;
    submit: string;
    pickChannel: string;
    submitting: string;
    started: string;
    last: string;
    statusUploading: string;
    statusPosting: string;
    statusDone: string;
    statusError: string;
    refreshStatus: string;
    viewPost: string;
  };
  upload: {
    faceNotInstalled: string;
    faceNotInstalledDesc: string;
    openDoctor: string;
    readyToProcess: string;
    pipelineConfig: string;
    newProject: string;
    pageTitle: string;
    pageSubtitle: string;
    supportedFormats: string;
    hwAccelHint: string;
    step1: string;
    step1Title: string;
    tabFile: string;
    tabUrl: string;
    dropPrompt: string;
    dropSub: string;
    browseFiles: string;
    fromWorkstation: string;
    readyToIngest: string;
    upTo4k: string;
    max500mb: string;
    multiAudio: string;
    directLinkLabel: string;
    urlPlaceholder: string;
    importUrl: string;
    gdrivePublic: string;
    step2: string;
    step2Title: string;
    showAdvanced: string;
    hideAdvanced: string;
    targetDuration: string;
    durationSub: string;
    optimalShorts: string;
    optimalReels: string;
    extendedClip: string;
    durationMax: string;
    targetClips: string;
    targetClipsDesc: string;
    decrease5: string;
    decrease1: string;
    increase1: string;
    increase5: string;
    aspectRatio: string;
    aspectDesc: string;
    customCropOverride: string;
    widthPx: string;
    heightPx: string;
    computedRatio: string;
    presetResolutions: string;
    speakerTracking: string;
    smartFaceTracking: string;
    smartFaceDesc: string;
    centerCrop: string;
    centerCropDesc: string;
    bRoll: string;
    bRollDesc: string;
    audioPacing: string;
    removeSilence: string;
    removeSilenceDesc: string;
    viralityThreshold: string;
    viralityMinimum: string;
    viralityDesc: string;
    viralityLoose: string;
    viralityRecommended: string;
    viralityStrict: string;
    targetPlatform: string;
    smartReframe: string;
    autoFaceLock: string;
    step3: string;
    step3Title: string;
    clipObjective: string;
    clipObjectiveTitle: string;
    pacingHeuristic: string;
    strategyTitle: string;
    captionStyleTitle: string;
    instructionsTitle: string;
    instructionsLabel: string;
    instructionsPlaceholder: string;
    instructionsNote: string;
    captionStyling: string;
    startProcessing: string;
    viewQueue: string;
    summaryTitle: string;
    presetPrefix: string;
    facialTrackingOn: string;
    durationLabel: string;
    clipSingular: string;
    clipPlural: string;
    estimatedCompute: string;
    pipelineName: string;
    processActionsAria: string;
    uploadingProcessing: string;
    started: string;
    toastSelectFile: string;
    toastUnsupportedExt: string;
    toastEnterUrl: string;
    toastInvalidUrl: string;
    toastCooldownWait: string;
    cooldownButtonLabel: string;
    toastUploadSuccess: string;
    toastUploadDesc: string;
    toastUploadFailed: string;
    ratios: {
      "9:16": { title: string; size: string; note: string; label: string };
      "16:9": { title: string; size: string; note: string; label: string };
      "1:1": { title: string; size: string; note: string; label: string };
      "4:5": { title: string; size: string; note: string; label: string };
    };
    strategies: {
      viral: { title: string; desc: string };
      tutorial: { title: string; desc: string };
      story: { title: string; desc: string };
      humor: { title: string; desc: string };
    };
    captionStyles: {
      hormozi: { label: string; description: string; summary: string };
      clean: { label: string; description: string; summary: string };
      cyber: { label: string; description: string; summary: string };
      karaoke: { label: string; description: string; summary: string };
    };
  };
  clips: {
    title: string;
    noJob: string;
    noJobDesc: string;
    openStudio: string;
    newProject: string;
    publishSocials: string;
    viralityScore: string;
    timecodeAdjust: string;
    inPoint: string;
    outPoint: string;
    rerender: string;
    downloadClip: string;
    downloadZip: string;
    captionsSync: string;
    all: string;
    viral: string;
    hook: string;
    broll: string;
    masterPlayer: string;
    clipTimeline: string;
    captionStyle: string;
    faceTracking: string;
    exportZip: string;
    generatedClips: string;
    ready: string;
    processing: string;
    rerenderBtn: string;
    resetBtn: string;
    failed: string;
    errorFallback: string;
    clipGeneratedSingular: string;
    clipGeneratedPlural: string;
    verticalLabel: string;
    processingWithAi: string;
    renderedReady: string;
    analyzing: string;
    previewAfterRender: string;
    aiHookReason: string;
    scoreLabel: string;
    clipTitleLabel: string;
    untitledClip: string;
    viralityReasonLabel: string;
    filterLabel: string;
    allClips: string;
    highVirality: string;
    hookHighlights: string;
    showingMoments: string;
    clipsPendingEmpty: string;
    clipNumber: string;
    download: string;
    processingChip: string;
    customizerTitle: string;
    aspectRatioLabel: string;
    aspectVertical: string;
    aspectSquare: string;
    captionTypography: string;
    autoEmoji: string;
    highlightActiveWord: string;
    reframeAnchorTitle: string;
    anchorSpeaker1: string;
    anchorSpeaker2: string;
    anchorAutopan: string;
    trimNudgeTitle: string;
    renderingClip: string;
    resetAiDefault: string;
    toastReset: string;
    toastRerendered: string;
    toastRerenderFailed: string;
    toastPreparingZip: string;
    toastZipDesc: string;
    toastZipFailed: string;
    toastPublishQueued: string;
    toastPublishDesc: string;
    toastPublishFailed: string;
    untitledProject: string;
    jobFailedTitle: string;
    jobLogsTitle: string;
    openSettingsBtn: string;
    tryNewProjectBtn: string;
    retryJobBtn: string;
    retryingJobBtn: string;
    toastRetryStarted: string;
    toastRetryFailed: string;
    noClipSelectedHint: string;
  };
  settings: {
    badge: string;
    version: string;
    title: string;
    subtitle: string;
    discard: string;
    save: string;
    saveSuccess: string;
    profile: string;
    profileTitle: string;
    profileSubtitle: string;
    changeAvatar: string;
    avatarHint: string;
    displayName: string;
    email: string;
    accountSecurity: string;
    accountSecuritySub: string;
    password: string;
    changePassword: string;
    credentialToken: string;
    credentialTokenHint: string;
    regenerateToken: string;
    copyToken: string;
    copied: string;
    aiModels: string;
    aiModelsTitle: string;
    aiModelsSubtitle: string;
    aiPrivacyBanner: string;
    provider: string;
    providerKeyDesc: string;
    providerLocalDesc: string;
    modelVersion: string;
    modelCountHint: string;
    loadingModels: string;
    liveModelHint: string;
    refreshModels: string;
    apiKey: string;
    configureKey: string;
    setKeyBtn: string;
    changeKeyBtn: string;
    noKeySet: string;
    requiredFor: string;
    testConnection: string;
    testing: string;
    connected: string;
    unchecked: string;
    privacyTitle: string;
    privacyDesc: string;
    pipeline: string;
    pipelineTitle: string;
    pipelineSubtitle: string;
    defaultResolution: string;
    defaultResolutionSub: string;
    audioEngine: string;
    audioEngineSub: string;
    whisperModel: string;
    autoCaptions: string;
    autoCaptionsSub: string;
    autoCaptionsHint: string;
    cloudStorage: string;
    cloudStorageSub: string;
    storageProvider: string;
    localStorage: string;
    standardStorageInfo: string;
    customRetentionHint: string;
    retentionPeriod: string;
    retentionSub: string;
    socialBuffer: string;
    socialBufferSub: string;
    bufferAccount: string;
    bufferKey: string;
    connectBuffer: string;
    toastModelsFound: string;
    toastModelsCount: string;
    toastModelsUpToDate: string;
    toastModelsError: string;
    toastConnectOk: string;
    toastConnectError: string;
    toastAvatarOk: string;
    toastAvatarError: string;
    toastTokenOk: string;
    toastTokenError: string;
    toastSaved: string;
    toastSaveError: string;
    toastKeySaved: string;
    toastKeySaveError: string;
    toastKeyRemoved: string;
    toastKeyRemoveError: string;
  };
  dialogs: {
    apiKey: {
      saveKey: string;
      saving: string;
      removeKey: string;
      replaceKey: string;
      detectKey: string;
      storedEncrypted: string;
      pastePrompt: string;
    };
    changePassword: {
      title: string;
      desc: string;
      oldPassword: string;
      newPassword: string;
      confirmPassword: string;
      submit: string;
      submitting: string;
    };
  };
}

const translations: Record<Locale, Translations> = {
  id: {
    common: {
      save: "Simpan",
      cancel: "Batal",
      loading: "Memuat...",
      error: "Terjadi kesalahan",
      success: "Berhasil",
      retry: "Coba Lagi",
      delete: "Hapus",
      close: "Tutup",
      back: "Kembali",
      or: "atau",
      active: "Aktif",
      guest: "Tamu",
      processing: "Memproses...",
    },
    landing: {
      brandName: "Clipping Studio",
      brandAria: "Beranda Clipping Studio",
      navAria: "Navigasi utama",
      mobileNavAria: "Navigasi mobile",
      openNavAria: "Buka navigasi",
      navFeatures: "Fitur",
      navHowItWorks: "Cara kerja",
      navFaq: "FAQ",
      hello: "Halo,",
      signIn: "Masuk",
      openWorkspace: "Buka workspace",
      startClipping: "Mulai clipping",
      languageLabel: "Bahasa",
      heroEyebrow: "WORKSPACE UNTUK KLIP VIDEO",
      heroTitlePrefix: "Dari video panjang,",
      heroTitleHighlight: "jadi klip",
      heroTitleSuffix: "untuk ditinjau.",
      heroLede:
        "Berjalan lokal di komputer kamu. Pilih Gemini, Claude, atau ChatGPT untuk membantu menemukan momen terbaik, lalu tinjau dan render klip sesuai kebutuhanmu.",
      heroWatch: "Lihat cara kerjanya",
      heroNote: "Upload, pilih opsi, tinjau hasil.",
      heroVisualAria: "Preview workflow Clipping Studio",
      heroScreenshotAlt: "Workspace Clipping Studio untuk mengunggah video dan mengatur opsi klip",
      proofLabel: "DIBUAT UNTUK",
      proofTags: ["podcaster", "content creator", "tim media", "video edukasi"],
      featuresEyebrow: "FITUR YANG TERSEDIA",
      featuresTitlePrefix: "Dari sumber yang sama,",
      featuresTitleHighlight: "lebih mudah ditinjau.",
      featuresLede:
        "Clipping Studio merapikan langkah dari video mentah ke beberapa opsi klip dalam satu workspace.",
      featuresCards: [
        {
          title: "Dapatkan kandidat momen",
          desc: "Pilih Gemini, Claude, atau ChatGPT. Lihat estimasi biaya token dalam USD/IDR dan pantau pemakaian tiap proyek.",
        },
        {
          title: "Atur format untuk tiap channel",
          desc: "Pilih 9:16, 1:1, 4:5, 16:9, atau asli. Gunakan fokus wajah, crop tengah, atau video utuh dengan latar blur.",
        },
        {
          title: "Tambahkan subtitle dan judul",
          desc: "Subtitle per kata dari Whisper lokal dengan file .srt, judul di atas video, penghapusan jeda, serta logo dan bumper per proyek.",
        },
        {
          title: "Jadwalkan lewat Buffer",
          desc: "Hubungkan satu atau beberapa akun untuk mengantre atau menjadwalkan klip ke Instagram, TikTok, Shorts, LinkedIn, X, dan Threads.",
        },
      ],
      transformEyebrow: "DARI SATU SUMBER",
      transformTitlePrefix: "Satu rekaman,",
      transformTitleHighlight: "beberapa opsi klip.",
      transformLede:
        "Mulai dari file lokal atau link yang didukung, lalu pilih format dan opsi render yang kamu perlukan.",
      transformSourceLabel: "VIDEO PANJANG",
      transformSourceDesc: "Podcast / webinar / tutorial",
      transformArrowLine1: "PILIHAN +",
      transformArrowLine2: "RENDER",
      transformOutputsLabel: "KLIP PENDEK",
      transformOutputs: ["Hook", "Insight", "Takeaway"],
      transformOutputsDesc: "Ditinjau sebelum diunduh",
      stepsEyebrow: "CARA KERJA",
      stepsTitlePrefix: "Tiga langkah dari video",
      stepsTitleHighlight: "ke klip yang bisa kamu tinjau.",
      stepsItems: [
        {
          title: "Masukkan video",
          desc: "Upload file dari komputer atau gunakan link video yang didukung aplikasi.",
        },
        {
          title: "Atur kebutuhanmu",
          desc: "Tentukan jumlah klip, durasi, rasio, layout, subtitle, dan opsi render.",
        },
        {
          title: "Tinjau hasilnya",
          desc: "Pantau progres realtime, cek setiap klip, lalu unduh hasil yang sesuai.",
        },
      ],
      productEyebrow: "WORKSPACE UNTUK PROSES BERULANG",
      productTitlePrefix: "Satu tempat untuk",
      productTitleHighlight: "mengelola klip.",
      productLede:
        "Mulai proyek, lihat progres, ubah opsi, dan kelola hasil tanpa berpindah-pindah konteks.",
      productBullets: [
        "Upload file atau link video",
        "Progres render & analisis realtime",
        "Editor I/O, render ulang, & integrasi Buffer",
      ],
      productImgAlt: "Pengaturan target platform dan aspect ratio di Clipping Studio",
      faqEyebrow: "FAQ",
      faqTitlePrefix: "Pertanyaan yang sering",
      faqTitleHighlight: "muncul sebelum mulai.",
      faqItems: [
        {
          q: "Apa itu Clipping Studio?",
          a: "Clipping Studio adalah workspace untuk mengubah video panjang menjadi beberapa klip pendek. Kamu bisa mengatur kebutuhan clipping, memantau progres, dan meninjau hasil dari satu aplikasi.",
        },
        {
          q: "Bagaimana cara memulai?",
          a: "Klik Mulai clipping, masukkan file video atau link yang didukung, lalu atur jumlah klip, durasi, rasio, dan opsi yang kamu perlukan.",
        },
        {
          q: "Format video apa yang bisa digunakan?",
          a: "Workspace saat ini menerima kontainer video yang didukung aplikasi, termasuk MP4, MOV, MKV, dan WEBM. Validasi file dilakukan saat upload.",
        },
        {
          q: "Apakah subtitle otomatis tersedia?",
          a: "Ya. Subtitle dapat diaktifkan dari pengaturan proyek dan diproses secara lokal menggunakan workflow transkripsi yang tersedia di aplikasi.",
        },
        {
          q: "Apakah saya harus mengirim video ke layanan lain?",
          a: "Deteksi wajah, transkripsi subtitle, penghapusan jeda, dan render ffmpeg berjalan lokal di komputer kamu. Hanya data analisis video atau transkrip yang dikirim ke penyedia AI pilihanmu (Gemini, Claude, atau ChatGPT) menggunakan API key milikmu sendiri.",
        },
        {
          q: "Apakah klip bisa langsung diposting ke media sosial?",
          a: "Bisa. Hubungkan satu atau beberapa akun Buffer untuk mengantre, menjadwalkan, atau memposting klip setelah selesai dirender ke Instagram Reels, TikTok, YouTube Shorts, LinkedIn, X, Threads, dan channel lain yang didukung Buffer.",
        },
      ],
      finalEyebrow: "WAKTUNYA MEMBUAT LEBIH BANYAK",
      finalTitlePrefix: "Siapkan klip dari",
      finalTitleHighlight: "video yang sudah kamu punya.",
      finalLede: "Mulai dari satu video yang sudah kamu punya.",
      footerTagline: "Workspace untuk menemukan, merender, dan meninjau klip video.",
      footerWorkspace: "Workspace",
      footerOpenApp: "Buka aplikasi",
      footerCopyright: "© 2026 Clipping Studio",
    },
    auth: {
      welcomeTitle: "Selamat datang di Clipping Studio",
      welcomeBackTitle: "Selamat datang kembali",
      registerDesc: "Ubah video panjang menjadi klip vertikal siap tinjau dalam hitungan menit.",
      signinDesc: "Masuk untuk melanjutkan antrean proyek dan klip Anda.",
      signInTab: "Masuk",
      createAccountTab: "Buat Akun",
      closeModal: "Tutup modal",
      uniqueHandle: "Handle kreator unik",
      emailPlaceholder: "nama@studioanda.com",
      emailOrUserPlaceholder: "Username atau Email",
      togglePassword: "Tampilkan atau sembunyikan kata sandi",
      passwordMinHint: "Minimal 8 karakter dengan angka dan simbol",
      passwordEnterHint: "Masukkan kata sandi akun Anda.",
      agreePrefix: "Saya menyetujui",
      termsOfService: "Ketentuan Layanan",
      and: "dan",
      privacyPolicy: "Kebijakan Privasi",
      createFreeAccount: "Buat Akun Gratis",
      signInBtn: "Masuk",
      processingBtn: "Memproses...",
      alreadyHaveAccount: "Sudah punya akun?",
      newToStudio: "Baru di Clipping Studio?",
      signInLink: "Masuk di sini",
      createAccountLink: "Buat akun",
      securityBadge: "Enkripsi 256-bit • Autentikasi Aman",
      errUsernameRequired: "Username wajib diisi.",
      errUsernameMin: "Username minimal 3 karakter.",
      errAgreeTerms: "Anda harus menyetujui Ketentuan Layanan.",
      errPasswordMin: "Kata sandi minimal 8 karakter.",
      errAuth: "Terjadi kesalahan saat autentikasi.",
      toastAccountCreated: "Akun berhasil dibuat!",
      toastWelcomeStudio: "Selamat datang di Clipping Studio.",
      toastSignedIn: "Berhasil masuk!",
      toastWelcomeBack: "Selamat datang kembali ke Clipping Studio.",
    },
    header: {
      studio: "Studio",
      pipelineSubtitle: "Pipeline Pemrosesan & Klip Video",
      exportPresets: "Preset Ekspor",
      personalWorkspace: "Workspace Pribadi",
      notifications: "Notifikasi",
      appearance: "Tampilan",
      switchLang: "Ganti ke Bahasa Inggris (Switch to English)",
      currentLang: "ID",
      projects: "Proyek",
      newProject: "Proyek Baru",
      settings: "Pengaturan",
      back: "Kembali",
      signIn: "Masuk",
    },
    sidebar: {
      studio: "Studio",
      clips: "Klip",
      recents: "Terbaru",
      noProjects: "Belum ada proyek.",
      uploadToStart: "Unggah video untuk mulai.",
      settings: "Pengaturan",
      signOut: "Keluar",
      signIn: "Masuk",
      readyCount: "{count} klip siap",
      failed: "Gagal diproses",
      queued: "Antrean...",
      untitledVideo: "Video Tanpa Judul",
      openMenu: "Buka menu navigasi",
      closeMenu: "Tutup menu navigasi",
      projects: "Proyek",
      newClip: "Klip Baru",
      guestTitle: "Mode tamu",
      guestDesc: "Masuk untuk mulai membuat klip.",
    },
    gallery: {
      pageTitle: "Proyek",
      pageSubtitle:
        "Semua video yang pernah Anda proses. Buka satu proyek untuk meninjau, merapikan, dan mengunduh klipnya.",
      projectCount: "{count} proyek",
      quickTitle: "Proyek Baru",
      quickSubtitle:
        "Taruh video atau tempel link, tulis arahan untuk AI, lalu proses dengan preset terakhir Anda.",
      sourceLabel: "Video sumber",
      urlPlaceholder: "Tempel link video (YouTube, TikTok, Google Drive)…",
      dropPrompt: "atau tarik file MP4, MOV, MKV, atau WebM ke kotak ini",
      dropActive: "Lepaskan untuk memakai video ini",
      browse: "Pilih File",
      removeSource: "Hapus pilihan video",
      queryLabel: "Arahan untuk AI (opsional)",
      queryPlaceholder:
        "Contoh: cari 5 hook founder yang energik, di bawah 45 detik, dengan pelajaran yang jelas",
      goToStudio: "Buka di Studio",
      process: "Proses",
      processing: "Memulai…",
      processHint: "Preset terakhir: {preset}",
      sourceRequired: "Pilih file video atau tempel link dulu.",
      invalidUrl: "Link tidak valid. Gunakan alamat yang diawali http:// atau https://.",
      unsupportedFile: "Format {ext} tidak didukung. Pakai MP4, MOV, M4V, MKV, atau WebM.",
      processStarted: "Proyek dibuat. AI mulai menganalisis video.",
      libraryLabel: "Pustaka proyek",
      searchPlaceholder: "Cari judul, link, ringkasan, atau judul klip…",
      searchLabel: "Cari proyek",
      time: {
        all: "Semua Waktu",
        today: "Hari Ini",
        yesterday: "Kemarin",
        week: "Minggu Ini",
        month: "Bulan Ini",
        older: "Lebih Lama",
      },
      status: {
        all: "Semua",
        ready: "Siap",
        processing: "Diproses",
        failed: "Gagal",
        pinned: "Disematkan",
      },
      state: {
        ready: "Siap",
        processing: "Diproses",
        queued: "Antre",
        failed: "Gagal",
      },
      pinnedGroup: "Disematkan",
      sourceFilter: "Sumber",
      sourceAll: "Semua Sumber",
      sourceUpload: "File Lokal",
      sourceUrl: "Link",
      aspectFilter: "Rasio",
      aspectAll: "Semua Rasio",
      agentFilter: "Agen AI",
      agentAll: "Semua Agen",
      sortLabel: "Urutkan",
      sort: {
        updated: "Terakhir Diubah",
        newest: "Terbaru Dibuat",
        name: "Nama (A–Z)",
        clips: "Klip Terbanyak",
        score: "Skor Tertinggi",
      },
      viewGrid: "Tampilan kisi",
      viewList: "Tampilan daftar",
      clipCount: "{count} klip",
      clipCountOne: "{count} klip",
      topScore: "Top {score}",
      noClipsYet: "Belum ada klip",
      menuLabel: "Opsi proyek {name}",
      openProject: "Buka Proyek",
      pin: "Sematkan",
      unpin: "Lepas Sematan",
      retry: "Coba Lagi",
      downloadAll: "Unduh Semua Klip",
      openFolder: "Buka Folder",
      stop: "Hentikan Proses",
      delete: "Hapus Proyek",
      deleteTitle: "Hapus proyek “{name}”?",
      deleteDesc:
        "Video sumber, semua klip, dan log proyek ini ikut terhapus dan tidak bisa dikembalikan.",
      deleteConfirm: "Hapus Proyek",
      deleted: "Proyek dihapus.",
      retryStarted: "Proyek dilanjutkan dari tahap terakhir.",
      stopped: "Proses dihentikan.",
      exportDone: "File ZIP klip tersimpan.",
      emptyTitle: "Belum ada proyek",
      emptyDesc: "Mulai dari kotak Proyek Baru di atas. Begini alurnya:",
      emptySteps: [
        "Taruh video panjang atau tempel link-nya.",
        "AI menandai momen yang layak dijadikan klip, lalu merender versi vertikalnya.",
        "Tinjau, rapikan titik potong, lalu unduh atau jadwalkan posting.",
      ],
      checkAgents: "Cek Agen AI",
      openStudio: "Buka Studio Lengkap",
      filteredTitle: "Tidak ada proyek yang cocok dengan “{query}”",
      filteredTitleNoQuery: "Tidak ada proyek yang cocok dengan filter ini",
      filteredDesc: "Coba kata lain atau hapus filter yang aktif.",
      clearFilters: "Hapus Filter",
      loading: "Memuat proyek…",
      untitled: "Video Tanpa Judul",
      progressLabel: "{pct}% selesai",
    },
    project: {
      backToProjects: "Semua Proyek",
      notFoundTitle: "Proyek tidak ditemukan",
      notFoundDesc: "Proyek ini mungkin sudah dihapus atau tautannya salah.",
      openFolder: "Buka Folder",
      stop: "Hentikan",
      transcriptTab: "Transkrip",
      transcriptPending: "Transkrip video muncul di sini setelah Whisper selesai.",
      transcriptNone:
        "Proyek ini tidak punya transkrip: videonya tanpa ucapan, atau dianalisis tanpa Whisper.",
      transcriptMeta: "{words} kata · Whisper {model}",
      transcriptCopy: "Salin",
      transcriptCopied: "Transkrip disalin",
      transcriptLoadFailed: "Transkrip tidak bisa dibaca.",
      transcriptInClip: "Bagian klip terpilih",
    },
    desktop: {
      pageTitle: "Pengaturan",
      pageSubtitle: "Agen AI, pemeriksaan sistem, dan akun untuk aplikasi desktop.",
      agentsTitle: "Agen AI Terpasang",
      agentsDesc:
        "Clipping Studio memakai alat AI yang sudah Anda pasang dan masuki di komputer ini, jadi tidak perlu kunci API.",
      rescan: "Pindai Ulang",
      scanning: "Memindai…",
      lastScan: "Dipindai {time}",
      statusReady: "Siap",
      statusReadyGui: "Siap lewat aplikasi",
      statusNeedsLogin: "Perlu masuk",
      statusGuiOnly: "Aplikasi terdeteksi",
      statusNotInstalled: "Belum terpasang",
      setDefault: "Jadikan Bawaan",
      isDefault: "Bawaan",
      model: "Model",
      customModel: "Model lain",
      customModelPlaceholder: "ID model, misalnya sonnet",
      video: "Bisa menonton video",
      transcriptOnly: "Transkrip + gambar diam",
      unverified: "Belum diuji",
      unverifiedHint:
        "Dukungan agen ini dibuat dari dokumentasinya dan belum diuji dengan instalasi nyata.",
      version: "Versi {v}",
      agentHintInstall: "Pasang {agent}, lalu jalankan {cmd} sekali di terminal untuk masuk.",
      agentHintLogin:
        "{agent} sudah terpasang, tapi belum masuk. Jalankan {cmd} di terminal, lalu masuk.",
      agentHintGui:
        "Aplikasi {app} terdeteksi. Klik Hubungkan di bagian MCP, lalu mulai analisis dari aplikasi itu.",
      mcpTitle: "Aplikasi AI via MCP",
      mcpDesc:
        "Untuk Claude Desktop, Antigravity, atau Codex Desktop: hubungkan sekali, lalu minta aplikasi itu menganalisis proyek yang menunggu.",
      connect: "Hubungkan",
      disconnect: "Putuskan",
      connected: "Terhubung",
      notDetected: "Tidak terdeteksi",
      connectedToast: "{app} terhubung. Buka ulang {app} agar perubahannya terbaca.",
      disconnectedToast: "{app} sudah diputus dari Clipping Studio.",
      mcpManual: "Isi manual untuk aplikasi lain",
      mcpManualHint:
        "Perintah ini untuk aplikasi AI lain yang mendukung MCP lewat stdio. ~ adalah folder rumah Anda.",
      mcpCopy: "Salin",
      mcpCopied: "Perintah disalin.",
      mcpUpdate: "Perbarui",
      mcpStale:
        "Terhubung ke salinan lain Clipping Studio. Klik Perbarui agar {app} memakai aplikasi ini.",
      mcpLastUsed: "Terhubung · terakhir dipakai {time}",
      mcpNotUsed: "Terhubung · belum dipakai",
      mcpClientsTitle: "Aplikasi yang pernah tersambung",
      updatedToast: "{app} diperbarui. Buka ulang {app} agar perubahannya terbaca.",
      mcpAgentOption: "Aplikasi AI (via MCP)",
      doctorTitle: "Pemeriksaan Sistem",
      doctorDesc: "Program pendukung yang dibutuhkan untuk mengolah video di komputer ini.",
      runDoctor: "Periksa Ulang",
      checking: "Memeriksa…",
      checkOk: "Siap",
      checkWarning: "Perlu perhatian",
      checkMissing: "Belum ada",
      checkError: "Galat",
      required: "Wajib",
      optional: "Opsional",
      disk: "Ruang kosong {free} GB dari {total} GB",
      dataDir: "Folder data",
      secretBackend: "Penyimpanan kredensial",
      secretKeychain: "Keychain sistem operasi",
      secretFile: "File terenkripsi (keychain sistem tidak tersedia)",
      accountTitle: "Akun",
      accountDesc:
        "Anda bisa melihat-lihat tanpa masuk. Membuat, memproses ulang, dan memposting klip perlu masuk.",
      signedInAs: "Masuk sebagai {name}",
      notSignedIn: "Belum masuk",
      processingTitle: "Pemrosesan",
      analysisMode: "Bahan untuk AI",
      analysisVideo: "Video + transkrip (lebih akurat untuk agen yang bisa menonton video)",
      analysisKeyframes: "Transkrip + gambar diam (lebih cepat dan hemat)",
      whisperModel: "Model transkripsi",
      whisperModelLabels: {
        small: "Cepat, akurasi cukup (~490 MB)",
        medium: "Seimbang (~1,5 GB)",
        "large-v3-turbo": "Paling akurat, lebih lambat (~1,6 GB)",
      },
      whisperLanguage: "Bahasa video",
      subtitleLanguage: "Bahasa subtitle",
      subtitleLanguageSame: "Sama dengan bahasa video",
      subtitleLanguageHint:
        "Bahasa Inggris diterjemahkan Whisper langsung di komputer ini. Bahasa lain diterjemahkan agen AI baris demi baris dan memakai sedikit kuota agen.",
      languageAuto: "Deteksi otomatis",
      languageAutoHint:
        "Whisper menebak bahasa dari 30 detik pertama. Pilih bahasanya kalau video dibuka dengan musik atau bahasa lain.",
      aiTimeout: "Batas waktu AI (menit)",
      maxJobs: "Proyek diproses bersamaan",
      maxRenders: "Klip dirender bersamaan",
      restartHint: "Berlaku setelah aplikasi dibuka ulang.",
      ytCookies: "Cookies YouTube",
      ytCookiesOff: "Tidak dipakai",
      ytCookiesHint:
        "Kalau YouTube meminta verifikasi bot, pilih browser tempat Anda masuk YouTube. Cookies dibaca langsung oleh yt-dlp dan tidak disimpan aplikasi.",
      advancedTitle: "Lanjutan",
      promptPack: "Izinkan ekspor prompt manual",
      promptPackDesc:
        "Untuk menyalin prompt ke chat AI di web lalu menempel JSON hasilnya. Nonaktif secara bawaan karena alur otomatis lebih andal.",
      telemetry: "Kirim statistik instalasi",
      telemetryDesc:
        "Hanya ID instalasi, versi aplikasi, sistem operasi, dan ID akun. Tanpa video, judul, transkrip, atau kunci.",
      saved: "Tersimpan",
      loadFailed: "Gagal memuat: {error}",
      agentLabel: "Agen AI",
      noAgent: "Belum ada agen AI yang siap",
      manageAgents: "Atur Agen",
    },
    publishing: {
      title: "Publikasi",
      desc: "Kirim klip ke media sosial lewat Buffer. Buffer mengambil video dari link publik, jadi klip diunggah dulu ke Cloudinary atau Cloudflare R2 milik Anda.",
      bufferTitle: "Akun Buffer",
      noAccounts: "Belum ada akun Buffer.",
      accountLabel: "Nama akun (opsional)",
      apiKey: "API key Buffer",
      apiKeyHint:
        "Buat API key di publish.buffer.com/settings/api. Key disimpan di keychain komputer ini, bukan di server.",
      addAccount: "Tambah akun",
      checkingKey: "Memeriksa key…",
      accountAdded: "Akun “{label}” ditambahkan.",
      removeAccount: "Hapus akun",
      removeAccountTitle: "Hapus “{label}” dari aplikasi ini?",
      removeAccountDesc:
        "API key-nya dihapus dari keychain. Post yang sudah terjadwal di Buffer tetap ada.",
      hostTitle: "Hosting video",
      hostActive: "Dipakai sekarang: {name}",
      hostNone: "Belum diatur. Klip tidak bisa diposting sebelum hosting video tersambung.",
      provider: "Layanan",
      secretKept: "Sudah tersimpan. Kosongkan kalau tidak diganti.",
      publicUrl: "URL publik bucket",
      publicUrlHint: "Alamat r2.dev atau domain sendiri, diawali https://",
      saveHost: "Simpan & pakai",
      testHost: "Tes koneksi",
      removeHost: "Hapus kredensial",
      hostSaved: "Hosting video disimpan.",
      hostRemoved: "Kredensial dihapus.",
      dialogTitle: "Posting “{title}”",
      dialogDesc: "Video diunggah ke {host}, lalu Buffer mengirimnya ke channel yang Anda pilih.",
      loadingChannels: "Memuat channel Buffer…",
      noChannels:
        "Belum ada channel yang bisa menerima video. Tambahkan akun Buffer di Pengaturan → Publikasi.",
      noHost: "Hosting video belum diatur, jadi klip belum bisa diposting.",
      openSettings: "Buka Pengaturan",
      channels: "Channel",
      disconnected: "terputus",
      noVideo: "tidak menerima video",
      text: "Teks posting",
      when: "Waktu posting",
      modeQueue: "Masuk antrean Buffer",
      modeNext: "Paling depan di antrean",
      modeNow: "Kirim sekarang",
      modeCustom: "Pilih tanggal & jam",
      dueAt: "Tanggal & jam",
      dueInvalid: "Pilih tanggal & jam yang belum lewat.",
      submit: "Posting ke {count} channel",
      pickChannel: "Pilih channel dulu",
      submitting: "Mengirim…",
      started: "Klip sedang diunggah, lalu dikirim ke Buffer.",
      last: "Posting terakhir",
      statusUploading: "Mengunggah video… {pct}%",
      statusPosting: "Mengirim ke Buffer…",
      statusDone: "Terkirim ke Buffer",
      statusError: "Gagal",
      refreshStatus: "Perbarui status",
      viewPost: "Lihat post",
    },
    upload: {
      faceNotInstalled: "Belum terpasang",
      faceNotInstalledDesc:
        "Pelacak wajah belum terpasang di perangkat ini, jadi video dipotong di tengah.",
      openDoctor: "Cek di Pengaturan",
      readyToProcess: "Siap diproses",
      pipelineConfig: "Konfigurasi Pipeline",
      newProject: "Proyek Baru",
      pageTitle: "Unggah & Pengaturan Sumber Video",
      pageSubtitle:
        "Pilih video panjang sumber, sesuaikan profil reframing algoritmik, pilih gaya subtitle dinamis, dan atur heuristik batas klip.",
      supportedFormats: "Didukung: MP4, MOV, MKV, WebM",
      hwAccelHint: "Mendukung render lokal cepat",
      step1: "1",
      step1Title: "Sumber Video Mentah",
      tabFile: "Unggah Video",
      tabUrl: "Link Video",
      dropPrompt: "Tarik & letakkan video utama di sini",
      dropSub: "Format MP4, MOV, MKV, atau WebM didukung hingga resolusi 4K",
      browseFiles: "Pilih File dari Komputer",
      fromWorkstation: "dari komputer lokal atau NAS Anda",
      readyToIngest: "Siap diproses • Klik untuk ganti",
      upTo4k: "Hingga 4K @ 60fps",
      max500mb: "Maks 500 MB",
      multiAudio: "Audio Multi-channel",
      directLinkLabel: "Link Sumber Video Langsung",
      urlPlaceholder: "Tempel URL YouTube, TikTok, Instagram, atau link video langsung...",
      importUrl: "Ambil & Proses",
      gdrivePublic: "Google Drive Publik",
      step2: "2",
      step2Title: "Heuristik Deteksi & Reframing",
      showAdvanced: "Tampilkan Kontrol Lanjutan",
      hideAdvanced: "Sembunyikan Kontrol Lanjutan",
      targetDuration: "Durasi Target Tiap Klip",
      durationSub: "Rentang batas durasi yang akan diekstrak AI",
      optimalShorts: "Sangat singkat & padat",
      optimalReels: "Optimal untuk Shorts & Reels",
      extendedClip: "Pembahasan mendalam & lengkap",
      durationMax: "Maks",
      targetClips: "Jumlah Target Klip",
      targetClipsDesc: "Jumlah klip yang diekstrak AI dari sumber ini (1 sampai 30 klip)",
      decrease5: "Kurangi 5 klip",
      decrease1: "Kurangi 1 klip",
      increase1: "Tambah 1 klip",
      increase5: "Tambah 5 klip",
      aspectRatio: "Rasio Aspek Target",
      aspectDesc: "Pilih rasio framing video keluaran untuk channel tujuan",
      customCropOverride: "Kustomisasi Resolusi Crop (dalam Piksel)",
      widthPx: "Lebar Target (px)",
      heightPx: "Tinggi Target (px)",
      computedRatio: "Rasio terhitung",
      presetResolutions: "Pilihan Cepat",
      speakerTracking: "Mekanisme Auto-Reframe Pembicara",
      smartFaceTracking: "Smart AI Face Tracking & Pan Dinamis",
      smartFaceDesc: "Kamera bergerak halus memusatkan wajah pembicara secara otomatis",
      centerCrop: "Center Fixed Crop",
      centerCropDesc: "Memotong bagian tengah tanpa pergerakan kamera",
      bRoll: "Sisipkan B-Roll Kontekstual Otomatis",
      bRollDesc: "Menghasilkan overlay visual relevan berdasarkan kata kunci topik pembicaraan",
      audioPacing: "Optimasi Audio & Dialog",
      removeSilence: "Pemotongan Jeda Hening & Kata Pengisi",
      removeSilenceDesc:
        "Memotong jeda diam > 0.4 detik dan membersihkan keraguan vokal ('uh', 'um')",
      viralityThreshold: "Ambang Batas Keyakinan Viralitas AI",
      viralityMinimum: "{pct}% Minimum",
      viralityDesc: "Hanya mengekstrak segmen dengan skor hook di persentil {pct}% teratas.",
      viralityLoose: "Longgar",
      viralityRecommended: "Disarankan",
      viralityStrict: "Ketat",
      targetPlatform: "Platform Target & Rasio Aspek",
      smartReframe: "Smart Reframe",
      autoFaceLock: "Kunci Wajah Otomatis",
      step3: "3",
      step3Title: "Tujuan Klip & Instruksi Khusus",
      clipObjective: "Pacing & Gaya Konten",
      clipObjectiveTitle: "Tujuan Klip & Nada Konten",
      pacingHeuristic: "Heuristik Pacing",
      strategyTitle: "Strategi Prompt Klip",
      captionStyleTitle: "Gaya Teks Subtitle Dinamis",
      instructionsTitle: "Instruksi Tambahan untuk AI",
      instructionsLabel: "Instruksi Khusus untuk AI (Opsional)",
      instructionsPlaceholder:
        "Contoh: Fokus pada poin inti pembahasan, hindari klip yang menyebut harga, jaga punchline pembicara tetap utuh...",
      instructionsNote: "Panduan opsional yang diikuti AI saat memilih dan memotong momen.",
      captionStyling: "Gaya Teks Subtitle",
      startProcessing: "Mulai Pemrosesan AI",
      viewQueue: "Antrean Klip",
      summaryTitle: "Ringkasan Produksi Otomatis",
      presetPrefix: "Preset",
      facialTrackingOn: "Pelacakan Wajah AKTIF",
      durationLabel: "Durasi",
      clipSingular: "klip",
      clipPlural: "klip",
      estimatedCompute: "Estimasi komputasi",
      pipelineName: "Pipeline Otomatis AI",
      processActionsAria: "Aksi pemrosesan",
      uploadingProcessing: "Mengunggah & Memproses...",
      started: "Berhasil Dimulai",
      toastSelectFile: "Pilih berkas video terlebih dahulu.",
      toastUnsupportedExt: "Format berkas {ext} tidak didukung. Gunakan MP4, MOV, MKV, atau WebM.",
      toastEnterUrl: "Masukkan link video yang valid.",
      toastInvalidUrl:
        "URL tidak valid. Gunakan tautan lengkap yang diawali http:// atau https://.",
      toastCooldownWait: "Tunggu {seconds} detik sebelum membuat proyek video baru.",
      cooldownButtonLabel: "Tunggu {seconds} dtk",
      toastUploadSuccess: "Video berhasil diunggah!",
      toastUploadDesc: "Proyek #{id} sedang dianalisis oleh AI.",
      toastUploadFailed: "Gagal memulai pemrosesan video.",
      ratios: {
        "9:16": {
          title: "TikTok / Shorts / Reels",
          size: "Vertikal 1080x1920",
          note: "Kunci Wajah Otomatis",
          label: "9:16 Vertikal TikTok",
        },
        "16:9": {
          title: "YouTube Standar",
          size: "Lanskap 1920x1080",
          note: "Klip Chapter Langsung",
          label: "16:9 YouTube Lanskap",
        },
        "1:1": {
          title: "Instagram & LinkedIn",
          size: "Persegi 1080x1080",
          note: "Banner Judul",
          label: "1:1 Persegi",
        },
        "4:5": {
          title: "Instagram Portrait",
          size: "Feed 1080x1350",
          note: "Layar Mobile Maksimal",
          label: "4:5 Instagram Portrait",
        },
      },
      strategies: {
        viral: {
          title: "Sorotan Viral",
          desc: "Kepadatan punchline tinggi, hook emosional kuat di 3 detik pertama",
        },
        tutorial: {
          title: "Tutorial & Insight",
          desc: "Pembahasan utuh dengan konteks dan kesimpulan yang jelas",
        },
        story: {
          title: "Cerita & Debat",
          desc: "Percakapan antar pembicara dengan dinamika tanya-jawab yang hidup",
        },
        humor: {
          title: "Humor & Reaksi",
          desc: "Punchline lucu, momen spontan, dan puncak tawa pembicara",
        },
      },
      captionStyles: {
        hormozi: {
          label: "Alex Hormozi Impact (Sorotan Emas)",
          description: "Skala dinamis kata demi kata di bagian bawah-tengah",
          summary: "Tipografi Kinetik Hormozi",
        },
        clean: {
          label: "Clean Minimal (Sans Putih)",
          description: "Subtitle dua baris rapi di bagian sepertiga bawah",
          summary: "Subtitle Clean Minimal",
        },
        cyber: {
          label: "Cyber Glow (Ungu Elektrik)",
          description: "Outline bercahaya dengan penekanan kata kunci",
          summary: "Subtitle Cyber Glow",
        },
        karaoke: {
          label: "Karaoke Bounce (Pastel Pop)",
          description: "Pantulan kata aktif yang dipusatkan di layar",
          summary: "Subtitle Karaoke Bounce",
        },
      },
    },
    clips: {
      title: "Hasil Klip & Pemantau AI",
      noJob: "Belum Ada Proyek Klip",
      noJobDesc:
        "Unggah video panjang Anda di Studio untuk membiarkan AI menganalisis dan memotong momen terbaik secara otomatis.",
      openStudio: "Buka Studio & Unggah Video",
      newProject: "Proyek Baru",
      publishSocials: "Publikasikan ke Medsos",
      viralityScore: "Skor Viralitas",
      timecodeAdjust: "Penyesuaian Timecode (In / Out)",
      inPoint: "Titik Mulai",
      outPoint: "Titik Akhir",
      rerender: "Render Ulang Klip",
      downloadClip: "Unduh Klip",
      downloadZip: "Unduh Semua (.ZIP)",
      captionsSync: "Subtitle & Transkrip Terpasang",
      all: "Semua",
      viral: "Viral (>80)",
      hook: "Hook Kuat",
      broll: "B-Roll",
      masterPlayer: "Master Player & Smart Reframe",
      clipTimeline: "Timeline Klip & Pemangkas",
      captionStyle: "Gaya Teks Subtitle",
      faceTracking: "Fokus Pembicara",
      exportZip: "Ekspor Semua (.ZIP)",
      generatedClips: "Klip Dihasilkan",
      ready: "Siap Dipakai",
      processing: "Memproses...",
      rerenderBtn: "Render Ulang Klip",
      resetBtn: "Atur Ulang",
      failed: "Gagal",
      errorFallback: "Terjadi kesalahan",
      clipGeneratedSingular: "Klip Dihasilkan",
      clipGeneratedPlural: "Klip Dihasilkan",
      verticalLabel: "Vertikal",
      processingWithAi: "Sedang memproses video dengan AI...",
      renderedReady: "Siap Dipakai",
      analyzing: "Menganalisis",
      previewAfterRender: "Pratinjau video akan tersedia setelah proses render.",
      aiHookReason: "Hook AI & Alasan",
      scoreLabel: "Skor",
      clipTitleLabel: "Judul Klip",
      untitledClip: "Klip Tanpa Judul",
      viralityReasonLabel: "Alasan Viralitas",
      filterLabel: "Filter Klip:",
      allClips: "Semua Klip ({count})",
      highVirality: "Viralitas Tinggi (80%+)",
      hookHighlights: "Sorotan Hook",
      showingMoments: "Menampilkan {shown} dari {total} momen",
      clipsPendingEmpty: "Klip sedang diproses atau belum dibuat.",
      clipNumber: "Klip {n}",
      download: "Unduh",
      processingChip: "Diproses",
      customizerTitle: "Kustomisasi Klip",
      aspectRatioLabel: "Rasio Aspek & Platform Target",
      aspectVertical: "9:16 Vertikal",
      aspectSquare: "1:1 Persegi",
      captionTypography: "Tipografi Subtitle & Gerakan",
      autoEmoji: "Sematkan Emoji Otomatis",
      highlightActiveWord: "Sorot Kata yang Sedang Diucapkan",
      reframeAnchorTitle: "Titik Fokus Tracking Reframe",
      anchorSpeaker1: "Pembicara 1: Pembicara Utama",
      anchorSpeaker2: "Pembicara 2: Moderator",
      anchorAutopan: "Auto-Pan Suara Aktif",
      trimNudgeTitle: "Titik Potong & Geser Waktu",
      renderingClip: "Merender Klip...",
      resetAiDefault: "Kembalikan ke Default AI",
      toastReset: "Pengaturan klip dikembalikan ke default.",
      toastRerendered: "Klip dirender ulang",
      toastRerenderFailed: "Gagal merender ulang klip.",
      toastPreparingZip: "Mempersiapkan berkas ZIP",
      toastZipDesc: "{count} klip sedang dikemas.",
      toastZipFailed: "Gagal mengunduh ZIP.",
      toastPublishQueued: "Berhasil masuk antrean publikasi",
      toastPublishDesc: "Klip dikirim ke media sosial melalui Buffer.",
      toastPublishFailed: "Gagal mengirim ke Buffer.",
      untitledProject: "Proyek #{id}",
      jobFailedTitle: "Pemrosesan Video Gagal",
      jobLogsTitle: "Log Proses Terakhir",
      openSettingsBtn: "Periksa Pengaturan & Kunci API",
      tryNewProjectBtn: "Coba Proyek Baru",
      retryJobBtn: "Coba Lagi dari Tahap Terakhir",
      retryingJobBtn: "Memulai Ulang...",
      toastRetryStarted: "Proyek dilanjutkan dari tahap terakhir.",
      toastRetryFailed: "Gagal mengulang proyek.",
      noClipSelectedHint: "Pilih atau tunggu klip dibuat untuk menyesuaikan pengaturan.",
    },
    settings: {
      badge: "Preferensi Sistem",
      version: "v3.4.2 Production",
      title: "Pengaturan Studio & Preferensi",
      subtitle:
        "Kelola profil pembuat konten, kunci API model AI, dan preferensi mesin rendering default.",
      discard: "Buang Perubahan",
      save: "Simpan Perubahan",
      saveSuccess:
        "Semua pengaturan berhasil diperbarui. Pipeline AI akan menggunakan model dan kredensial yang dipilih pada tugas berikutnya.",
      profile: "Profil Pengguna",
      profileTitle: "Profil Pengguna & Identitas Kreator",
      profileSubtitle: "Atur identitas ekspor, detail akun, dan token kredensial.",
      changeAvatar: "Ganti Foto Profil",
      avatarHint: "JPG, PNG, atau WebP hingga 5MB.",
      displayName: "Nama Tampilan",
      email: "Alamat Email",
      accountSecurity: "Keamanan Akun",
      accountSecuritySub: "Perbarui kata sandi login akun Anda kapan saja.",
      password: "Kata Sandi",
      changePassword: "Ubah Kata Sandi",
      credentialToken: "Token Kredensial (Akses CLI & API)",
      credentialTokenHint:
        "Token autentikasi lokal untuk integrasi baris perintah CLI dan bot worker.",
      regenerateToken: "Buat Ulang Token",
      copyToken: "Salin Token",
      copied: "Tersalin!",
      aiModels: "Kunci API Model AI",
      aiModelsTitle: "Model AI & Deteksi Hook",
      aiModelsSubtitle:
        "Pilih penyedia dan model AI yang digunakan untuk analisis momen dan deteksi hook.",
      aiPrivacyBanner:
        "Hubungkan kunci API Gemini, OpenAI, atau Anthropic Anda untuk memakai model pilihan tanpa penyimpanan data pihak ketiga.",
      provider: "Penyedia Model",
      providerKeyDesc: "Menggunakan kunci API Anda sendiri",
      providerLocalDesc: "Berjalan di GPU lokal / server Clipping Studio",
      modelVersion: "Versi Model",
      modelCountHint: "{count} model tersedia",
      loadingModels: "Memuat daftar model yang tersedia...",
      liveModelHint: "Model aktif dari API penyedia.",
      refreshModels: "Muat Ulang Daftar Model",
      apiKey: "Kunci API",
      configureKey: "Atur Kunci API",
      setKeyBtn: "Atur Kunci",
      changeKeyBtn: "Ubah Kunci",
      noKeySet: "Kunci belum diatur",
      requiredFor: "Wajib untuk {model}",
      testConnection: "Uji Koneksi",
      testing: "Menguji...",
      connected: "Terhubung ✓",
      unchecked: "Belum Diuji",
      privacyTitle: "Jaminan Privasi Data 100%",
      privacyDesc:
        "Saat menggunakan kredensial API Anda sendiri, seluruh frame video dan momen transkrip dievaluasi langsung tanpa penyimpanan data oleh penyedia AI.",
      pipeline: "Pengaturan Pipeline",
      pipelineTitle: "Aturan Pipeline & Default Render",
      pipelineSubtitle: "Konfigurasi resolusi default, transkripsi audio, dan subtitle otomatis.",
      defaultResolution: "Resolusi Default",
      defaultResolutionSub: "Dimensi standar untuk ekspor klip vertikal & persegi.",
      audioEngine: "Mesin Audio & Transkripsi",
      audioEngineSub:
        "Model Whisper lokal untuk mendeteksi kata dan menghasilkan subtitle otomatis.",
      whisperModel: "Model Whisper",
      autoCaptions: "Subtitle Otomatis (Gaya Hormozi)",
      autoCaptionsSub:
        "Sematkan subtitle beranimasi dengan penyorotan kata aktif pada setiap klip.",
      autoCaptionsHint: "Menggunakan timestamp per kata hasil transkrip Whisper.",
      cloudStorage: "Penyimpanan Media Cloud",
      cloudStorageSub: "Simpan file klip sementara untuk dibagikan atau dikirim ke media sosial.",
      storageProvider: "Penyedia Penyimpanan",
      localStorage: "Penyimpanan Lokal (Default)",
      standardStorageInfo:
        "Penyimpanan lokal standar menyimpan berkas klip di server selama {hours} jam sebelum otomatis dibersihkan. Unduh klip Anda sebelum kedaluwarsa, atau hubungkan Cloudinary/Cloudflare R2 untuk masa simpan kustom.",
      customRetentionHint:
        "Berkas yang lebih lama dari masa simpan ini akan dihapus dari penyimpanan {provider} Anda.",
      retentionPeriod: "Masa Simpan File Klip",
      retentionSub: "Batas waktu penyimpanan sebelum berkas render klip otomatis dibersihkan.",
      socialBuffer: "Penerbitan Media Sosial (Buffer)",
      socialBufferSub:
        "Jadwalkan atau unggah klip langsung ke Instagram Reels, TikTok, YouTube Shorts.",
      bufferAccount: "Nama Akun Buffer",
      bufferKey: "Kunci API Buffer *",
      connectBuffer: "Hubungkan Akun Buffer",
      toastModelsFound: "Daftar model {provider} dimuat",
      toastModelsCount: "{count} model tersedia ditemukan.",
      toastModelsUpToDate: "Daftar model {provider} sudah mutakhir.",
      toastModelsError: "Gagal mengambil daftar model.",
      toastConnectOk: "Koneksi {provider} berhasil!",
      toastConnectError: "Koneksi gagal. Periksa API key {provider}.",
      toastAvatarOk: "Foto profil berhasil diperbarui.",
      toastAvatarError: "Gagal mengunggah foto profil.",
      toastTokenOk: "Credential token berhasil diperbarui!",
      toastTokenError: "Gagal memperbarui token.",
      toastSaved: "Pengaturan berhasil disimpan.",
      toastSaveError: "Gagal menyimpan pengaturan.",
      toastKeySaved: "API key {provider} tersimpan.",
      toastKeySaveError: "Gagal menyimpan API key.",
      toastKeyRemoved: "API key {provider} dihapus.",
      toastKeyRemoveError: "Gagal menghapus API key.",
    },
    dialogs: {
      apiKey: {
        saveKey: "Simpan Kunci",
        saving: "Menyimpan...",
        removeKey: "Hapus Kunci",
        replaceKey: "Kunci baru akan menggantikan kunci tersimpan.",
        detectKey: "Digunakan untuk deteksi hook klip dengan AI.",
        storedEncrypted: "Disimpan terenkripsi. Hanya 4 karakter terakhir yang ditampilkan.",
        pastePrompt: "Tempel kunci API Anda.",
      },
      changePassword: {
        title: "Ubah Kata Sandi",
        desc: "Minimal 8 karakter dengan kombinasi angka & simbol.",
        oldPassword: "Kata Sandi Lama",
        newPassword: "Kata Sandi Baru",
        confirmPassword: "Konfirmasi Kata Sandi Baru",
        submit: "Simpan Kata Sandi",
        submitting: "Menyimpan...",
      },
    },
  },
  en: {
    common: {
      save: "Save",
      cancel: "Cancel",
      loading: "Loading...",
      error: "An error occurred",
      success: "Success",
      retry: "Retry",
      delete: "Delete",
      close: "Close",
      back: "Back",
      or: "or",
      active: "Active",
      guest: "Guest",
      processing: "Processing...",
    },
    landing: {
      brandName: "Clipping Studio",
      brandAria: "Clipping Studio home",
      navAria: "Primary navigation",
      mobileNavAria: "Mobile navigation",
      openNavAria: "Open navigation menu",
      navFeatures: "Features",
      navHowItWorks: "How it works",
      navFaq: "FAQ",
      hello: "Hello,",
      signIn: "Sign in",
      openWorkspace: "Open workspace",
      startClipping: "Start clipping",
      languageLabel: "Language",
      heroEyebrow: "VIDEO CLIPPING WORKSPACE",
      heroTitlePrefix: "From long-form video,",
      heroTitleHighlight: "into clips",
      heroTitleSuffix: "ready to review.",
      heroLede:
        "Runs locally on your machine. Pick Gemini, Claude, or ChatGPT to pinpoint the strongest moments, then inspect and render clips tailored to each channel.",
      heroWatch: "See how it works",
      heroNote: "Upload, configure options, review clips.",
      heroVisualAria: "Clipping Studio workflow preview",
      heroScreenshotAlt: "Clipping Studio workspace for uploading videos and setting clip presets",
      proofLabel: "BUILT FOR",
      proofTags: ["podcasters", "content creators", "media teams", "educational channels"],
      featuresEyebrow: "INCLUDED CAPABILITIES",
      featuresTitlePrefix: "From a single source,",
      featuresTitleHighlight: "easier to review.",
      featuresLede:
        "Clipping Studio streamlines every step from raw long-form footage into reviewable short clips inside one workspace.",
      featuresCards: [
        {
          title: "Extract candidate moments",
          desc: "Choose Gemini, Claude, or ChatGPT. Inspect estimated token cost in USD/IDR and track usage across every project.",
        },
        {
          title: "Format for every channel",
          desc: "Export in 9:16, 1:1, 4:5, 16:9, or original framing. Switch between face tracking, center crop, or blurred background.",
        },
        {
          title: "Synced captions & titles",
          desc: "Word-timed subtitles powered by local Whisper with .srt export, top title overlays, silence trimming, and custom branding.",
        },
        {
          title: "Schedule via Buffer",
          desc: "Connect one or more Buffer profiles to queue and schedule finished clips to Instagram, TikTok, Shorts, LinkedIn, X, and Threads.",
        },
      ],
      transformEyebrow: "FROM ONE RECORDING",
      transformTitlePrefix: "One recording,",
      transformTitleHighlight: "multiple clip cuts.",
      transformLede:
        "Start from a local video file or supported public link, then choose framing and render presets that match your channels.",
      transformSourceLabel: "LONG VIDEO",
      transformSourceDesc: "Podcast / webinar / tutorial",
      transformArrowLine1: "CURATE +",
      transformArrowLine2: "RENDER",
      transformOutputsLabel: "SHORT CLIPS",
      transformOutputs: ["Hook", "Insight", "Takeaway"],
      transformOutputsDesc: "Reviewed before export",
      stepsEyebrow: "HOW IT WORKS",
      stepsTitlePrefix: "Three steps from footage",
      stepsTitleHighlight: "to reviewable clips.",
      stepsItems: [
        {
          title: "Add your source video",
          desc: "Upload a file directly from disk or paste a supported video URL.",
        },
        {
          title: "Dial in clip rules",
          desc: "Set clip count, duration bounds, aspect ratio, reframing layout, subtitles, and pacing.",
        },
        {
          title: "Review & export",
          desc: "Follow live render progress, fine-tune in/out points on each cut, and download the keepers.",
        },
      ],
      productEyebrow: "REPEATABLE PRODUCTION WORKSPACE",
      productTitlePrefix: "One place to",
      productTitleHighlight: "manage every cut.",
      productLede:
        "Start projects, follow live pipeline status, adjust presets, and organize exported clips without context switching.",
      productBullets: [
        "Local video upload or public link import",
        "Realtime AI analysis & render progress",
        "In/Out trimmer, per-clip rerender & Buffer publishing",
      ],
      productImgAlt: "Target platform and aspect ratio settings inside Clipping Studio",
      faqEyebrow: "FAQ",
      faqTitlePrefix: "Common questions",
      faqTitleHighlight: "before you start.",
      faqItems: [
        {
          q: "What is Clipping Studio?",
          a: "Clipping Studio is a workspace that turns long-form recordings into multiple short clips. You can configure extraction preferences, monitor render progress, and review outputs in one place.",
        },
        {
          q: "How do I get started?",
          a: "Click Start clipping, add a video file or supported link, then set your clip count, duration range, aspect ratio, and subtitle options.",
        },
        {
          q: "Which video formats are supported?",
          a: "The workspace currently accepts standard containers including MP4, MOV, MKV, and WEBM, validated immediately on upload.",
        },
        {
          q: "Are automated captions included?",
          a: "Yes. Enable captions in project presets to transcribe and burn word-timed subtitles locally via Whisper.",
        },
        {
          q: "Do I have to upload my raw video to a third-party SaaS?",
          a: "Face detection, Whisper transcription, silence trimming, and FFmpeg rendering all run locally on your machine. Only video analysis requests or transcripts are sent to your chosen AI provider (Gemini, Claude, or ChatGPT) with your own API key.",
        },
        {
          q: "Can clips be published directly to social channels?",
          a: "Yes. Connect one or more Buffer accounts to queue, schedule, or publish rendered clips to Instagram Reels, TikTok, YouTube Shorts, LinkedIn, X, Threads, and other supported Buffer channels.",
        },
      ],
      finalEyebrow: "READY TO SHIP MORE CLIPS",
      finalTitlePrefix: "Produce clips from",
      finalTitleHighlight: "the footage you already have.",
      finalLede: "Start with a single recording from your library.",
      footerTagline: "Workspace to discover, render, and review short video clips.",
      footerWorkspace: "Workspace",
      footerOpenApp: "Open app",
      footerCopyright: "© 2026 Clipping Studio",
    },
    auth: {
      welcomeTitle: "Welcome to Clipping Studio",
      welcomeBackTitle: "Welcome back",
      registerDesc: "Transform long-form videos into reviewable vertical clips in minutes.",
      signinDesc: "Sign in to pick up where your clip queue left off.",
      signInTab: "Sign In",
      createAccountTab: "Create Account",
      closeModal: "Close modal",
      uniqueHandle: "Unique creator handle",
      emailPlaceholder: "alex@creativestudio.ai",
      emailOrUserPlaceholder: "Username or Email",
      togglePassword: "Toggle password visibility",
      passwordMinHint: "At least 8 characters with numbers & symbols",
      passwordEnterHint: "Enter your account password.",
      agreePrefix: "I agree to Clipping Studio",
      termsOfService: "Terms of Service",
      and: "and",
      privacyPolicy: "Privacy Policy",
      createFreeAccount: "Create Free Account",
      signInBtn: "Sign In",
      processingBtn: "Processing...",
      alreadyHaveAccount: "Already have an account?",
      newToStudio: "New to Clipping Studio?",
      signInLink: "Sign in",
      createAccountLink: "Create account",
      securityBadge: "Enterprise 256-bit encryption • Secure Authentication",
      errUsernameRequired: "Username is required.",
      errUsernameMin: "Username must be at least 3 characters.",
      errAgreeTerms: "You must agree to the Terms of Service.",
      errPasswordMin: "Password must be at least 8 characters.",
      errAuth: "Authentication error occurred.",
      toastAccountCreated: "Account created!",
      toastWelcomeStudio: "Welcome to Clipping Studio.",
      toastSignedIn: "Signed in!",
      toastWelcomeBack: "Welcome back to Clipping Studio.",
    },
    header: {
      studio: "Studio",
      pipelineSubtitle: "Video Ingestion & Clipping Pipeline",
      exportPresets: "Export Presets",
      personalWorkspace: "Personal Workspace",
      notifications: "Notifications",
      appearance: "Appearance",
      switchLang: "Ubah ke Bahasa Indonesia (Switch to Indonesian)",
      currentLang: "EN",
      projects: "Projects",
      newProject: "New Project",
      settings: "Settings",
      back: "Back",
      signIn: "Sign In",
    },
    sidebar: {
      studio: "Studio",
      clips: "Clips",
      recents: "Recents",
      noProjects: "No projects yet.",
      uploadToStart: "Upload a video to get started.",
      settings: "Settings",
      signOut: "Sign Out",
      signIn: "Sign In",
      readyCount: "{count} ready",
      failed: "Processing failed",
      queued: "Queued...",
      untitledVideo: "Untitled Video",
      openMenu: "Open navigation menu",
      closeMenu: "Close navigation menu",
      projects: "Projects",
      newClip: "New Clip",
      guestTitle: "Guest mode",
      guestDesc: "Sign in to start creating clips.",
    },
    gallery: {
      pageTitle: "Projects",
      pageSubtitle:
        "Every video you've processed. Open a project to review, trim, and download its clips.",
      projectCount: "{count} projects",
      quickTitle: "New Project",
      quickSubtitle:
        "Drop a video or paste a link, tell the AI what to look for, then process with your last preset.",
      sourceLabel: "Source video",
      urlPlaceholder: "Paste a video link (YouTube, TikTok, Google Drive)…",
      dropPrompt: "or drag an MP4, MOV, MKV, or WebM file onto this box",
      dropActive: "Drop to use this video",
      browse: "Choose File",
      removeSource: "Remove selected video",
      queryLabel: "Instructions for the AI (optional)",
      queryPlaceholder: "e.g. Find 5 energetic founder hooks under 45s with clear takeaways",
      goToStudio: "Open in Studio",
      process: "Process",
      processing: "Starting…",
      processHint: "Last preset: {preset}",
      sourceRequired: "Choose a video file or paste a link first.",
      invalidUrl: "That link isn't valid. Use an address that starts with http:// or https://.",
      unsupportedFile: "{ext} isn't supported. Use MP4, MOV, M4V, MKV, or WebM.",
      processStarted: "Project created. The AI is analyzing the video.",
      libraryLabel: "Project library",
      searchPlaceholder: "Search titles, links, summaries, or clip titles…",
      searchLabel: "Search projects",
      time: {
        all: "All Time",
        today: "Today",
        yesterday: "Yesterday",
        week: "This Week",
        month: "This Month",
        older: "Older",
      },
      status: {
        all: "All",
        ready: "Ready",
        processing: "Processing",
        failed: "Failed",
        pinned: "Pinned",
      },
      state: {
        ready: "Ready",
        processing: "Processing",
        queued: "Queued",
        failed: "Failed",
      },
      pinnedGroup: "Pinned",
      sourceFilter: "Source",
      sourceAll: "All Sources",
      sourceUpload: "Local File",
      sourceUrl: "Link",
      aspectFilter: "Aspect",
      aspectAll: "All Aspects",
      agentFilter: "AI Agent",
      agentAll: "All Agents",
      sortLabel: "Sort",
      sort: {
        updated: "Recently Updated",
        newest: "Newest",
        name: "Name (A–Z)",
        clips: "Most Clips",
        score: "Highest Score",
      },
      viewGrid: "Grid view",
      viewList: "List view",
      clipCount: "{count} clips",
      clipCountOne: "{count} clip",
      topScore: "Top {score}",
      noClipsYet: "No clips yet",
      menuLabel: "Options for {name}",
      openProject: "Go to Project",
      pin: "Pin",
      unpin: "Unpin",
      retry: "Retry",
      downloadAll: "Download All Clips",
      openFolder: "Open Folder",
      stop: "Stop Processing",
      delete: "Delete Project",
      deleteTitle: "Delete “{name}”?",
      deleteDesc:
        "The source video, all clips, and this project's logs are deleted and can't be restored.",
      deleteConfirm: "Delete Project",
      deleted: "Project deleted.",
      retryStarted: "Resuming from the last finished stage.",
      stopped: "Processing stopped.",
      exportDone: "Clip ZIP saved.",
      emptyTitle: "No projects yet",
      emptyDesc: "Start from the New Project box above. Here's how it works:",
      emptySteps: [
        "Drop a long video or paste its link.",
        "The AI flags clip-worthy moments, then renders vertical versions.",
        "Review, fine-tune the cut points, then download or schedule posts.",
      ],
      checkAgents: "Check AI Agents",
      openStudio: "Open Full Studio",
      filteredTitle: "No projects match “{query}”",
      filteredTitleNoQuery: "No projects match these filters",
      filteredDesc: "Try another search or clear the active filters.",
      clearFilters: "Clear Filters",
      loading: "Loading projects…",
      untitled: "Untitled Video",
      progressLabel: "{pct}% done",
    },
    project: {
      backToProjects: "All Projects",
      notFoundTitle: "Project not found",
      notFoundDesc: "It may have been deleted, or the link is wrong.",
      openFolder: "Open Folder",
      stop: "Stop",
      transcriptTab: "Transcript",
      transcriptPending: "The video's transcript appears here when Whisper finishes.",
      transcriptNone:
        "This project has no transcript: the video has no speech, or it was analysed without Whisper.",
      transcriptMeta: "{words} words · Whisper {model}",
      transcriptCopy: "Copy",
      transcriptCopied: "Transcript copied",
      transcriptLoadFailed: "The transcript could not be read.",
      transcriptInClip: "Part of the selected clip",
    },
    desktop: {
      pageTitle: "Settings",
      pageSubtitle: "AI agents, system checks, and your account for the desktop app.",
      agentsTitle: "Installed AI Agents",
      agentsDesc:
        "Clipping Studio uses the AI tools you already installed and signed in to on this computer, so no API key is needed.",
      rescan: "Scan Again",
      scanning: "Scanning…",
      lastScan: "Scanned {time}",
      statusReady: "Ready",
      statusReadyGui: "Ready via app",
      statusNeedsLogin: "Needs sign-in",
      statusGuiOnly: "App detected",
      statusNotInstalled: "Not installed",
      setDefault: "Make Default",
      isDefault: "Default",
      model: "Model",
      customModel: "Other model",
      customModelPlaceholder: "Model ID, for example sonnet",
      video: "Can watch video",
      transcriptOnly: "Transcript + still frames",
      unverified: "Not tested",
      unverifiedHint:
        "Support for this agent follows its documentation and has not been tested with a real install.",
      version: "Version {v}",
      agentHintInstall: "Install {agent}, then run {cmd} once in a terminal to sign in.",
      agentHintLogin:
        "{agent} is installed but not signed in. Run {cmd} in a terminal and sign in.",
      agentHintGui:
        "{app} is installed. Click Connect in the MCP section, then start the analysis from that app.",
      mcpTitle: "AI Apps via MCP",
      mcpDesc:
        "For Claude Desktop, Antigravity, or Codex Desktop: connect once, then ask that app to analyze the waiting project.",
      connect: "Connect",
      disconnect: "Disconnect",
      connected: "Connected",
      notDetected: "Not detected",
      connectedToast: "{app} connected. Restart {app} so it picks up the change.",
      disconnectedToast: "{app} is disconnected from Clipping Studio.",
      mcpManual: "Manual setup for other apps",
      mcpManualHint:
        "This command is for other AI apps that support MCP over stdio. ~ is your home folder.",
      mcpCopy: "Copy",
      mcpCopied: "Command copied.",
      mcpUpdate: "Update",
      mcpStale:
        "Connected to another copy of Clipping Studio. Click Update so {app} uses this one.",
      mcpLastUsed: "Connected · last used {time}",
      mcpNotUsed: "Connected · not used yet",
      mcpClientsTitle: "Apps that connected",
      updatedToast: "{app} updated. Restart {app} so it picks up the change.",
      mcpAgentOption: "AI app (via MCP)",
      doctorTitle: "System Check",
      doctorDesc: "Helper programs this computer needs to process video.",
      runDoctor: "Check Again",
      checking: "Checking…",
      checkOk: "Ready",
      checkWarning: "Needs attention",
      checkMissing: "Missing",
      checkError: "Error",
      required: "Required",
      optional: "Optional",
      disk: "{free} GB free of {total} GB",
      dataDir: "Data folder",
      secretBackend: "Credential storage",
      secretKeychain: "Operating system keychain",
      secretFile: "Encrypted file (system keychain unavailable)",
      accountTitle: "Account",
      accountDesc:
        "You can look around without signing in. Creating, reprocessing, and posting clips need an account.",
      signedInAs: "Signed in as {name}",
      notSignedIn: "Not signed in",
      processingTitle: "Processing",
      analysisMode: "What the AI receives",
      analysisVideo: "Video + transcript (more accurate for agents that can watch video)",
      analysisKeyframes: "Transcript + still frames (faster, uses less quota)",
      whisperModel: "Transcription model",
      whisperModelLabels: {
        small: "Fast, decent accuracy (~490 MB)",
        medium: "Balanced (~1.5 GB)",
        "large-v3-turbo": "Most accurate, slower (~1.6 GB)",
      },
      whisperLanguage: "Video language",
      subtitleLanguage: "Subtitle language",
      subtitleLanguageSame: "Same as the video",
      subtitleLanguageHint:
        "English is translated by Whisper on this computer. Other languages are translated line by line by your AI agent, which uses a little agent quota.",
      languageAuto: "Detect automatically",
      languageAutoHint:
        "Whisper guesses the language from the first 30 seconds. Pick it yourself if the video opens with music or another language.",
      aiTimeout: "AI time limit (minutes)",
      maxJobs: "Projects processed at once",
      maxRenders: "Clips rendered at once",
      restartHint: "Takes effect after the app restarts.",
      ytCookies: "YouTube cookies",
      ytCookiesOff: "Off",
      ytCookiesHint:
        "If YouTube asks for bot verification, pick the browser where you are signed in to YouTube. yt-dlp reads the cookies directly; the app does not store them.",
      advancedTitle: "Advanced",
      promptPack: "Allow manual prompt export",
      promptPackDesc:
        "Copy the prompt into a web AI chat and paste back the JSON it returns. Off by default because the automatic flow is more reliable.",
      telemetry: "Send install statistics",
      telemetryDesc:
        "Only an install ID, app version, operating system, and account ID. No videos, titles, transcripts, or keys.",
      saved: "Saved",
      loadFailed: "Could not load: {error}",
      agentLabel: "AI agent",
      noAgent: "No AI agent is ready yet",
      manageAgents: "Manage Agents",
    },
    publishing: {
      title: "Publishing",
      desc: "Post clips to social media through Buffer. Buffer fetches videos from a public link, so clips are uploaded to your own Cloudinary or Cloudflare R2 first.",
      bufferTitle: "Buffer accounts",
      noAccounts: "No Buffer accounts yet.",
      accountLabel: "Account name (optional)",
      apiKey: "Buffer API key",
      apiKeyHint:
        "Create an API key at publish.buffer.com/settings/api. It is stored in this computer's keychain, not on a server.",
      addAccount: "Add account",
      checkingKey: "Checking key…",
      accountAdded: "Added “{label}”.",
      removeAccount: "Remove account",
      removeAccountTitle: "Remove “{label}” from this app?",
      removeAccountDesc:
        "Its API key is deleted from the keychain. Posts already scheduled in Buffer stay there.",
      hostTitle: "Video hosting",
      hostActive: "In use: {name}",
      hostNone: "Not set up. Clips can't be posted until a video host is connected.",
      provider: "Service",
      secretKept: "Saved. Leave empty to keep it.",
      publicUrl: "Bucket public URL",
      publicUrlHint: "The r2.dev address or your own domain, starting with https://",
      saveHost: "Save & use",
      testHost: "Test connection",
      removeHost: "Remove credentials",
      hostSaved: "Video hosting saved.",
      hostRemoved: "Credentials removed.",
      dialogTitle: "Post “{title}”",
      dialogDesc: "The video is uploaded to {host}, then Buffer sends it to the channels you pick.",
      loadingChannels: "Loading Buffer channels…",
      noChannels: "No channel can take videos yet. Add a Buffer account in Settings → Publishing.",
      noHost: "No video host is set up, so clips can't be posted yet.",
      openSettings: "Open Settings",
      channels: "Channels",
      disconnected: "disconnected",
      noVideo: "no video posts",
      text: "Post text",
      when: "When to post",
      modeQueue: "Add to the Buffer queue",
      modeNext: "Top of the queue",
      modeNow: "Post now",
      modeCustom: "Pick a date & time",
      dueAt: "Date & time",
      dueInvalid: "Pick a date and time in the future.",
      submit: "Post to {count} channel(s)",
      pickChannel: "Pick a channel first",
      submitting: "Sending…",
      started: "Uploading the clip, then sending it to Buffer.",
      last: "Last post",
      statusUploading: "Uploading video… {pct}%",
      statusPosting: "Sending to Buffer…",
      statusDone: "Sent to Buffer",
      statusError: "Failed",
      refreshStatus: "Refresh status",
      viewPost: "View post",
    },
    upload: {
      faceNotInstalled: "Not installed",
      faceNotInstalledDesc:
        "The face tracker isn't installed on this device, so videos are center-cropped.",
      openDoctor: "Check in Settings",
      readyToProcess: "Ready to process",
      pipelineConfig: "Pipeline Config",
      newProject: "New Project",
      pageTitle: "Upload & Source Video Setup",
      pageSubtitle:
        "Select long-form source footage, tune algorithmic reframing profiles, select kinetic caption presets, and set intelligent clip boundary heuristics.",
      supportedFormats: "Supported: MP4, MOV, MKV, WebM",
      hwAccelHint: "Hardware-accelerated local rendering available",
      step1: "1",
      step1Title: "Raw Video Source",
      tabFile: "Upload Video",
      tabUrl: "Video Link",
      dropPrompt: "Drag & drop master video here",
      dropSub: "MP4, MOV, MKV, or WebM supported up to 4K resolution",
      browseFiles: "browse files",
      fromWorkstation: "from your local workstation or NAS",
      readyToIngest: "Ready for ingestion • Click to replace",
      upTo4k: "Up to 4K @ 60fps",
      max500mb: "Max 500 MB",
      multiAudio: "Multi-channel Audio",
      directLinkLabel: "Direct Video Source Link",
      urlPlaceholder: "Paste YouTube, TikTok, Instagram, or direct video URL...",
      importUrl: "Fetch & Process",
      gdrivePublic: "Google Drive Public Share",
      step2: "2",
      step2Title: "Detection & Reframing Heuristics",
      showAdvanced: "Show Advanced Controls",
      hideAdvanced: "Hide Advanced Controls",
      targetDuration: "Target Clip Duration",
      durationSub: "Range of clip lengths to be extracted by AI",
      optimalShorts: "Snappy & to the point",
      optimalReels: "Optimal for Shorts & Reels",
      extendedClip: "In-depth & comprehensive breakdown",
      durationMax: "Max",
      targetClips: "Target Clips Count",
      targetClipsDesc: "Number of clips AI will extract from this source (1 to 30 clips)",
      decrease5: "Decrease 5 clips",
      decrease1: "Decrease 1 clip",
      increase1: "Increase 1 clip",
      increase5: "Increase 5 clips",
      aspectRatio: "Target Aspect Ratio",
      aspectDesc: "Select output video framing ratio for your target channel",
      customCropOverride: "Custom Dimensional Crop Override (in Pixels)",
      widthPx: "Target Width (px)",
      heightPx: "Target Height (px)",
      computedRatio: "Computed ratio",
      presetResolutions: "Quick Presets",
      speakerTracking: "Speaker Auto-Reframe Mechanics",
      smartFaceTracking: "Smart AI Face Tracking & Dynamic Pan",
      smartFaceDesc: "Smooth camera drift centering speaker face automatically",
      centerCrop: "Center Fixed Crop",
      centerCropDesc: "Static center framing without camera movement",
      bRoll: "Auto-Insert Contextual B-Roll",
      bRollDesc: "Synthesizes relevant visual overlays based on speech noun keywords",
      audioPacing: "Audio & Speech Optimization",
      removeSilence: "Silence & Filler Word Elimination",
      removeSilenceDesc: "Cuts dead pauses > 0.4s and removes vocal hesitations ('uh', 'um')",
      viralityThreshold: "AI Virality Confidence Threshold",
      viralityMinimum: "{pct}% Minimum",
      viralityDesc: "Extracts only segments scored in the top {pct}% percentile of hook strength.",
      viralityLoose: "Loose",
      viralityRecommended: "Recommended",
      viralityStrict: "Strict",
      targetPlatform: "Target Platform & Aspect Ratio",
      smartReframe: "Smart Reframe",
      autoFaceLock: "Auto Face Lock",
      step3: "3",
      step3Title: "Clip Objective & Custom Tone",
      clipObjective: "Pacing & Content Objective",
      clipObjectiveTitle: "Clip Objective & Tone",
      pacingHeuristic: "Pacing Heuristic",
      strategyTitle: "Clipping Prompt Strategy",
      captionStyleTitle: "Kinetic Captioning Style",
      instructionsTitle: "Additional Instructions",
      instructionsLabel: "Custom AI Directives (Optional)",
      instructionsPlaceholder:
        "Example: Focus on the key takeaway, avoid clips that mention pricing, keep the speaker's punchline intact...",
      instructionsNote: "Optional guidance the AI follows when picking and cutting moments.",
      captionStyling: "Caption Style Preset",
      startProcessing: "Start AI Pipeline",
      viewQueue: "Clips Queue",
      summaryTitle: "Automated Production Summary",
      presetPrefix: "Preset",
      facialTrackingOn: "Facial Tracking ON",
      durationLabel: "Duration",
      clipSingular: "clip",
      clipPlural: "clips",
      estimatedCompute: "Estimated compute",
      pipelineName: "AI Automated Pipeline",
      processActionsAria: "Process actions",
      uploadingProcessing: "Uploading & Processing...",
      started: "Started",
      toastSelectFile: "Select a video file first.",
      toastUnsupportedExt: "File format {ext} is not supported. Use MP4, MOV, MKV, or WebM.",
      toastEnterUrl: "Enter a valid video URL.",
      toastInvalidUrl: "Invalid URL. Enter a full link starting with http:// or https://.",
      toastCooldownWait: "Wait {seconds}s before creating a new video project.",
      cooldownButtonLabel: "Wait {seconds}s",
      toastUploadSuccess: "Video uploaded!",
      toastUploadDesc: "Project #{id} is now being analyzed by AI.",
      toastUploadFailed: "Failed to start video processing.",
      ratios: {
        "9:16": {
          title: "TikTok / Shorts / Reels",
          size: "Vertical 1080x1920",
          note: "Auto Face Lock",
          label: "9:16 Vertical TikTok",
        },
        "16:9": {
          title: "YouTube Standard",
          size: "Landscape 1920x1080",
          note: "Direct Chapter Clips",
          label: "16:9 YouTube Landscape",
        },
        "1:1": {
          title: "Instagram & LinkedIn",
          size: "Square 1080x1080",
          note: "Headlines Banner",
          label: "1:1 Square",
        },
        "4:5": {
          title: "Instagram Portrait",
          size: "Feed 1080x1350",
          note: "Maximum Mobile Real Estate",
          label: "4:5 Instagram Portrait",
        },
      },
      strategies: {
        viral: {
          title: "Viral Highlights",
          desc: "High punchline density, strong emotional hook in first 3s",
        },
        tutorial: {
          title: "Tutorial & Insight",
          desc: "Complete thoughts, setup, contextual payoff",
        },
        story: {
          title: "Story & Debate",
          desc: "Multi-speaker exchange, back-and-forth tension",
        },
        humor: {
          title: "Humor & Reaction",
          desc: "Punchlines, unexpected outbursts, sudden laugh peaks",
        },
      },
      captionStyles: {
        hormozi: {
          label: "Alex Hormozi Impact (Neon Gold Highlight)",
          description: "Word-by-word dynamic scale, bottom-center anchored",
          summary: "Hormozi Kinetic Typography",
        },
        clean: {
          label: "Clean Minimal (White Sans)",
          description: "Two-line subtitles in the lower third",
          summary: "Clean Minimal Captions",
        },
        cyber: {
          label: "Cyber Glow (Electric Violet)",
          description: "Glowing outline with punch-in on keywords",
          summary: "Cyber Glow Captions",
        },
        karaoke: {
          label: "Karaoke Bounce (Pastel Pop)",
          description: "Bouncing active word, center anchored",
          summary: "Karaoke Bounce Captions",
        },
      },
    },
    clips: {
      title: "Clip Results & AI Output Monitor",
      noJob: "No Clip Projects Yet",
      noJobDesc:
        "Upload your long-form footage in Studio to let AI detect strong hooks and render clips automatically.",
      openStudio: "Open Studio & Upload Video",
      newProject: "New Project",
      publishSocials: "Publish to Socials",
      viralityScore: "Virality Score",
      timecodeAdjust: "Timecode Fine-Tuning (In / Out)",
      inPoint: "In Point",
      outPoint: "Out Point",
      rerender: "Re-render Clip",
      downloadClip: "Download Clip",
      downloadZip: "Download All (.ZIP)",
      captionsSync: "Synced Subtitles & Transcript Included",
      all: "All",
      viral: "Viral (>80)",
      hook: "Strong Hook",
      broll: "B-Roll",
      masterPlayer: "Master Player & Smart Reframe",
      clipTimeline: "Clip Timeline & Trimmer",
      captionStyle: "Caption Style",
      faceTracking: "Speaker Focus",
      exportZip: "Bulk Export (ZIP)",
      generatedClips: "Generated Clips",
      ready: "Ready",
      processing: "Processing...",
      rerenderBtn: "Rerender Clip",
      resetBtn: "Reset",
      failed: "Failed",
      errorFallback: "An error occurred",
      clipGeneratedSingular: "Clip Generated",
      clipGeneratedPlural: "Clips Generated",
      verticalLabel: "Vertical",
      processingWithAi: "Processing video with AI...",
      renderedReady: "Rendered Ready",
      analyzing: "Analyzing",
      previewAfterRender: "Video preview will appear once rendering completes.",
      aiHookReason: "AI Hook & Reason",
      scoreLabel: "Score",
      clipTitleLabel: "Clip Title",
      untitledClip: "Untitled Clip",
      viralityReasonLabel: "Virality Reason",
      filterLabel: "Filter Clips:",
      allClips: "All Clips ({count})",
      highVirality: "High Virality (80%+)",
      hookHighlights: "Hook Highlights",
      showingMoments: "Showing {shown} of {total} moments",
      clipsPendingEmpty: "Clips are still processing or none generated yet.",
      clipNumber: "Clip {n}",
      download: "Download",
      processingChip: "Processing",
      customizerTitle: "Clip Customizer",
      aspectRatioLabel: "Aspect Ratio & Target Platform",
      aspectVertical: "9:16 Vertical",
      aspectSquare: "1:1 Square",
      captionTypography: "Caption Typography & Motion",
      autoEmoji: "Auto-Emoji Injection",
      highlightActiveWord: "Highlight Active Spoken Word",
      reframeAnchorTitle: "Smart Reframe Tracking Anchor",
      anchorSpeaker1: "Speaker 1: Keynote Speaker",
      anchorSpeaker2: "Speaker 2: Stage Moderator",
      anchorAutopan: "Auto-Pan Active Voice",
      trimNudgeTitle: "Trim Points & Millisecond Nudge",
      renderingClip: "Rendering Clip...",
      resetAiDefault: "Reset Edits to AI Default",
      toastReset: "Clip settings reset to defaults.",
      toastRerendered: "Clip re-rendered",
      toastRerenderFailed: "Failed to re-render clip.",
      toastPreparingZip: "Preparing ZIP archive",
      toastZipDesc: "Packaging {count} clips.",
      toastZipFailed: "Failed to download ZIP.",
      toastPublishQueued: "Queued for publishing",
      toastPublishDesc: "Clip sent to social channels via Buffer.",
      toastPublishFailed: "Failed to publish to Buffer.",
      untitledProject: "Project #{id}",
      jobFailedTitle: "Video Processing Failed",
      jobLogsTitle: "Recent Process Logs",
      openSettingsBtn: "Check Settings & API Key",
      tryNewProjectBtn: "Start New Project",
      retryJobBtn: "Retry from Last Stage",
      retryingJobBtn: "Retrying...",
      toastRetryStarted: "Resuming project from the last completed stage.",
      toastRetryFailed: "Failed to retry project.",
      noClipSelectedHint: "Select or wait for a clip to customize these options.",
    },
    settings: {
      badge: "System Preferences",
      version: "v3.4.2 Production",
      title: "Studio Settings & Preferences",
      subtitle:
        "Manage your creator profile, configure custom AI model API keys, and default rendering engine preferences.",
      discard: "Discard",
      save: "Save Changes",
      saveSuccess:
        "All settings updated successfully. AI pipeline will use the selected model and credentials on next job.",
      profile: "User Profile",
      profileTitle: "User Profile & Creator Identity",
      profileSubtitle: "Configure export branding, account details, and credential token.",
      changeAvatar: "Change Avatar",
      avatarHint: "JPG, PNG or WebP up to 5MB.",
      displayName: "Display Name",
      email: "Email Address",
      accountSecurity: "Account Security",
      accountSecuritySub: "Update your account login password anytime.",
      password: "Password",
      changePassword: "Change Password",
      credentialToken: "Credential Token (CLI & API Access)",
      credentialTokenHint:
        "Local authentication token for command-line CLI integrations and worker bots.",
      regenerateToken: "Regenerate Token",
      copyToken: "Copy Token",
      copied: "Copied!",
      aiModels: "AI Model Keys",
      aiModelsTitle: "AI Models & Hook Detection",
      aiModelsSubtitle:
        "Configure which vision/language provider and model handles clip analysis and hook scoring.",
      aiPrivacyBanner:
        "Connect your own Gemini, OpenAI, or Anthropic API key to use custom models with zero third-party data retention.",
      provider: "AI Provider",
      providerKeyDesc: "Uses your own API key",
      providerLocalDesc: "Runs on local Clipping Studio GPUs",
      modelVersion: "Model Version",
      modelCountHint: "{count} available models",
      loadingModels: "Loading available models...",
      liveModelHint: "Active model from provider API.",
      refreshModels: "Refresh Available Models",
      apiKey: "API Key",
      configureKey: "Configure Key",
      setKeyBtn: "Set API Key",
      changeKeyBtn: "Change Key",
      noKeySet: "No key set",
      requiredFor: "Required for {model}",
      testConnection: "Test Connection",
      testing: "Testing...",
      connected: "Connected ✓",
      unchecked: "Unchecked",
      privacyTitle: "Zero Data Training Guarantee",
      privacyDesc:
        "When using your own API credentials, all video frames and transcript moments are evaluated directly with zero retention by AI providers.",
      pipeline: "Pipeline Preferences",
      pipelineTitle: "Pipeline Rules & Rendering Defaults",
      pipelineSubtitle:
        "Configure default resolution, audio transcription, and auto-caption defaults.",
      defaultResolution: "Default Resolution",
      defaultResolutionSub: "Standard canvas dimension for vertical & square exports.",
      audioEngine: "Audio & Transcription Engine",
      audioEngineSub: "Local Whisper model to detect speech and generate timed subtitles.",
      whisperModel: "Whisper Model",
      autoCaptions: "Auto-Captions (Hormozi Style)",
      autoCaptionsSub: "Burn animated word-by-word highlighted captions onto each clip.",
      autoCaptionsHint: "Uses word-level timestamp boundaries derived from Whisper transcripts.",
      cloudStorage: "Cloud Media Storage",
      cloudStorageSub: "Store temporary clip assets for sharing or social publishing.",
      storageProvider: "Storage Provider",
      localStorage: "Local Storage (Default)",
      standardStorageInfo:
        "Standard storage keeps files on server for {hours} hours before automatic cleanup. Download your clips before they expire, or connect Cloudinary or Cloudflare R2 to choose your own retention.",
      customRetentionHint:
        "Files older than this retention window are deleted from your {provider} storage.",
      retentionPeriod: "Clip Retention Period",
      retentionSub: "How long generated clips remain before automatic cleanup.",
      socialBuffer: "Social Publishing (Buffer)",
      socialBufferSub:
        "Schedule or publish clips directly to Instagram Reels, TikTok, YouTube Shorts.",
      bufferAccount: "Buffer Account Name",
      bufferKey: "Buffer API Key *",
      connectBuffer: "Connect Buffer Account",
      toastModelsFound: "Loaded {provider} models",
      toastModelsCount: "{count} available models found.",
      toastModelsUpToDate: "{provider} model list is up to date.",
      toastModelsError: "Failed to fetch available models.",
      toastConnectOk: "{provider} connection succeeded!",
      toastConnectError: "Connection failed. Check your {provider} API key.",
      toastAvatarOk: "Profile photo updated.",
      toastAvatarError: "Failed to upload profile photo.",
      toastTokenOk: "Credential token updated!",
      toastTokenError: "Failed to regenerate token.",
      toastSaved: "Settings saved.",
      toastSaveError: "Failed to save settings.",
      toastKeySaved: "{provider} API key saved.",
      toastKeySaveError: "Failed to save API key.",
      toastKeyRemoved: "{provider} API key removed.",
      toastKeyRemoveError: "Failed to remove API key.",
    },
    dialogs: {
      apiKey: {
        saveKey: "Save Key",
        saving: "Saving...",
        removeKey: "Remove key",
        replaceKey: "The new key replaces your saved key.",
        detectKey: "Used for hook detection with AI.",
        storedEncrypted: "Stored encrypted. Only the last 4 characters are shown after saving.",
        pastePrompt: "Paste your API key.",
      },
      changePassword: {
        title: "Change Password",
        desc: "At least 8 characters with numbers & symbols.",
        oldPassword: "Old Password",
        newPassword: "New Password",
        confirmPassword: "Confirm New Password",
        submit: "Update Password",
        submitting: "Updating...",
      },
    },
  },
};

const LOCALE_STORAGE_KEY = "clipping_studio_locale";

interface I18nContextType {
  locale: Locale;
  t: Translations;
  setLocale: (l: Locale) => void;
  toggleLocale: () => void;
}

const I18nContext = createContext<I18nContextType | undefined>(undefined);

export function I18nProvider({ children }: { children: ReactNode }) {
  const [locale, setLocaleState] = useState<Locale>("id");

  useEffect(() => {
    try {
      const saved = localStorage.getItem(LOCALE_STORAGE_KEY);
      if (saved === "id" || saved === "en") {
        setLocaleState(saved);
      }
    } catch {
      // ignore storage errors
    }
  }, []);

  const setLocale = useCallback((newLocale: Locale) => {
    setLocaleState(newLocale);
    try {
      localStorage.setItem(LOCALE_STORAGE_KEY, newLocale);
    } catch {
      // ignore storage errors
    }
  }, []);

  const toggleLocale = useCallback(() => {
    setLocaleState((prev) => {
      const next: Locale = prev === "id" ? "en" : "id";
      try {
        localStorage.setItem(LOCALE_STORAGE_KEY, next);
      } catch {
        // ignore
      }
      return next;
    });
  }, []);

  return (
    <I18nContext.Provider
      value={{
        locale,
        t: translations[locale],
        setLocale,
        toggleLocale,
      }}
    >
      {children}
    </I18nContext.Provider>
  );
}

export function useI18n(): I18nContextType {
  const ctx = useContext(I18nContext);
  if (!ctx) {
    throw new Error("useI18n must be used within an I18nProvider");
  }
  return ctx;
}
