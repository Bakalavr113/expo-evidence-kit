import CryptoKit
import Foundation

#if canImport(onnxruntime_objc)
import onnxruntime_objc
#endif

enum RerankerFailure: String, Error {
  case unavailable = "RERANKER_UNAVAILABLE"
  case download = "DOWNLOAD_FAILED"
  case checksum = "CHECKSUM_MISMATCH"
  case inference = "INFERENCE_FAILED"
}

/// Fetches one file into Caches and publishes it only after its SHA-256 matches.
final class ModelDownload: NSObject, URLSessionDownloadDelegate {
  private let progress: (Int64) -> Void
  private let staged: URL
  private var moved = false
  private var continuation: CheckedContinuation<Void, Error>?

  private init(staged: URL, progress: @escaping (Int64) -> Void) {
    self.staged = staged
    self.progress = progress
  }

  static func prune(keeping names: [String]) throws {
    let files = FileManager.default
    let folder = try files.url(
      for: .cachesDirectory, in: .userDomainMask, appropriateFor: nil, create: true
    )
    .appendingPathComponent("evidence-reranker", isDirectory: true)
    if !files.fileExists(atPath: folder.path) { return }
    for file in try files.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
    where !names.contains(file.lastPathComponent) {
      try files.removeItem(at: file)
    }
  }

  static func fetch(_ url: String, sha256: String, bytes: Int,
                    progress: @escaping (Int64) -> Void) async throws -> String {
    guard let source = URL(string: url), source.scheme == "https",
          sha256.range(of: "^[0-9a-f]{64}$", options: .regularExpression) != nil
    else { throw StoreError.InvalidRequest }
    let files = FileManager.default
    let folder = try files.url(for: .cachesDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
      .appendingPathComponent("evidence-reranker", isDirectory: true)
    try files.createDirectory(at: folder, withIntermediateDirectories: true)
    let target = folder.appendingPathComponent(sha256)
    if files.fileExists(atPath: target.path) {
      if let size = try? target.resourceValues(forKeys: [.fileSizeKey]).fileSize,
        size == bytes, (try? digest(target)) == sha256
      {
        return target.path
      }
      try files.removeItem(at: target)
    }
    let staged = folder.appendingPathComponent(UUID().uuidString)
    defer { try? files.removeItem(at: staged) }
    let download = ModelDownload(staged: staged, progress: progress)
    let session = URLSession(configuration: .ephemeral, delegate: download, delegateQueue: nil)
    defer { session.finishTasksAndInvalidate() }
    try await withCheckedThrowingContinuation {
      download.continuation = $0
      session.downloadTask(with: source).resume()
    }
    guard try staged.resourceValues(forKeys: [.fileSizeKey]).fileSize == bytes,
      try digest(staged) == sha256
    else { throw RerankerFailure.checksum }
    try files.moveItem(at: staged, to: target)
    return target.path
  }

  private static func digest(_ file: URL) throws -> String {
    let handle = try FileHandle(forReadingFrom: file)
    defer { try? handle.close() }
    var hash = SHA256()
    while try autoreleasepool(invoking: {
      guard let chunk = try handle.read(upToCount: 1 << 20), !chunk.isEmpty else { return false }
      hash.update(data: chunk)
      return true
    }) {}
    return hash.finalize().map { String(format: "%02x", $0) }.joined()
  }

  func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didWriteData: Int64,
                  totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64) {
    progress(totalBytesWritten)
  }

  func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {
    guard (downloadTask.response as? HTTPURLResponse)?.statusCode == 200 else { return }
    moved = (try? FileManager.default.moveItem(at: location, to: staged)) != nil
  }

  func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
    if error == nil, moved { continuation?.resume() } else { continuation?.resume(throwing: RerankerFailure.download) }
    continuation = nil
  }
}

#if canImport(onnxruntime_objc)
/// Runs on one serial queue. The store never waits for it.
final class Reranker {
  static let available = true
  private let tokenizer: PairTokenizer
  private let environment: ORTEnv
  private let session: ORTSession
  private let output: String

  init(model: String, tokenizer path: String) throws {
    tokenizer = try PairTokenizer(path: path)
    environment = try ORTEnv(loggingLevel: .warning)
    let options = try ORTSessionOptions()
    try options.setIntraOpNumThreads(2)
    session = try ORTSession(env: environment, modelPath: model, sessionOptions: options)
    guard let name = try session.outputNames().first else { throw RerankerFailure.inference }
    output = name
  }

  func score(_ question: String, _ passages: [String]) throws -> [Double] {
    let pairs = try tokenizer.encode(question: question, passages: passages)
    let shape = [NSNumber(value: pairs.rows), NSNumber(value: pairs.columns)]
    let tensor = { (data: Data) in
      try ORTValue(tensorData: NSMutableData(data: data), elementType: .int64, shape: shape)
    }
    let inputs = ["input_ids": try tensor(pairs.ids), "attention_mask": try tensor(pairs.mask)]
    let result = try session.run(withInputs: inputs, outputNames: [output], runOptions: nil)
    guard let data = try result[output]?.tensorData() as Data?, data.count == passages.count * 4
    else { throw RerankerFailure.inference }
    return data.withUnsafeBytes { raw in
      raw.bindMemory(to: Float.self).map { 1 / (1 + exp(-Double($0))) }
    }
  }
}
#else
/// The app was built without the `reranker` plugin option, so ONNX Runtime is absent.
final class Reranker {
  static let available = false
  init(model: String, tokenizer: String) throws { throw RerankerFailure.unavailable }
  func score(_ question: String, _ passages: [String]) throws -> [Double] { throw RerankerFailure.unavailable }
}
#endif
