import 'package:flutter/material.dart';

import 'ui.dart';

/// The Images tab (F5). Owned by team B; a placeholder until then.
class ImagesPage extends StatefulWidget {
  const ImagesPage({super.key});

  @override
  State<ImagesPage> createState() => ImagesPageState();
}

class ImagesPageState extends State<ImagesPage> {
  /// Home's ADD IMAGE button on this tab.
  Future<void> add() async => toast(context, 'Images arrive in F5');

  @override
  Widget build(BuildContext context) => const ComingSoon('Images arrive in F5');
}
