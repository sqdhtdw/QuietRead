export interface WebDavPresetOption {
  label: string;
  url: string;
}

export interface WebDavProgressUpdate {
  bookId: string;
  title: string;
  chapterIndex: number;
  scrollRatio: number;
  anchorSnippet: string;
}

export interface WebDavSyncSummary {
  syncedAt: number;
  booksMatched: number;
  booksImported: number;
  booksUploaded: number;
  progressUpdated: WebDavProgressUpdate[];
  bookmarksMerged: number;
  highlightsMerged: number;
  aiMessagesMerged: number;
  rulesMerged: number;
  statsMerged: number;
  groupsUpdated: boolean;
  remoteNotModified: boolean;
  uploadedSnapshot: boolean;
}

export interface WebDavSyncCompletedEvent {
  syncedAt: number;
  silent: boolean;
  updatedProgressBooks: WebDavProgressUpdate[];
  booksImported: number;
  annotationsUpdatedBookIds: string[];
  rulesMerged: number;
  statsMerged: number;
  groupsUpdated: boolean;
}
